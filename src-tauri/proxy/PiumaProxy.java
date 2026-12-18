package io.netty.bootstrap;

import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelDuplexHandler;
import io.netty.channel.ChannelFuture;
import io.netty.channel.ChannelFutureListener;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelPromise;
import io.netty.channel.socket.SocketChannel;
import io.netty.util.ReferenceCountUtil;
import io.netty.util.concurrent.ScheduledFuture;

import java.net.ConnectException;
import java.net.Inet4Address;
import java.net.Inet6Address;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.TimeUnit;

public final class PiumaProxy extends ChannelDuplexHandler implements ChannelFutureListener, Runnable {
    private static final InetSocketAddress RELAY;
    private static final byte[] USER = "piuma".getBytes(StandardCharsets.US_ASCII);
    private static final byte[] TOKEN;

    static {
        InetSocketAddress relay = null;
        byte[] token = null;
        String spec = System.getenv("PIUMA_PROXY");
        if (spec != null) {
            int colon = spec.indexOf(':');
            try {
                if (colon > 0 && colon < spec.length() - 1) {
                    relay = new InetSocketAddress(InetAddress.getByAddress(new byte[] {127, 0, 0, 1}), Integer.parseInt(spec.substring(0, colon)));
                    token = spec.substring(colon + 1).getBytes(StandardCharsets.US_ASCII);
                }
            } catch (Exception e) {
                relay = null;
            }
        }
        RELAY = relay;
        TOKEN = token;
    }

    public static void attach(Channel channel) {
        if (channel instanceof SocketChannel) {
            channel.pipeline().addFirst("piuma-proxy", new PiumaProxy());
        }
    }

    static boolean direct(InetSocketAddress target) {
        InetAddress a = target.getAddress();
        if (a == null) {
            return false;
        }
        if (a.isLoopbackAddress() || a.isSiteLocalAddress() || a.isLinkLocalAddress() || a.isAnyLocalAddress()) {
            return true;
        }
        byte[] b = a.getAddress();
        return a instanceof Inet6Address && (b[0] & 0xfe) == 0xfc;
    }

    private ChannelHandlerContext ctx;
    private ChannelPromise outer;
    private ScheduledFuture<?> timeout;
    private ByteBuf in;
    private String host;
    private int port;
    private int step;
    private boolean done;
    private final List<Object> queued = new ArrayList<Object>();

    @Override
    public void connect(ChannelHandlerContext ctx, SocketAddress remote, SocketAddress local, ChannelPromise promise) {
        if (!(remote instanceof InetSocketAddress) || direct((InetSocketAddress) remote)) {
            done = true;
            ctx.pipeline().remove(this);
            ctx.connect(remote, local, promise);
            return;
        }
        if (RELAY == null) {
            promise.tryFailure(new ConnectException("Piuma proxy isn't configured"));
            return;
        }
        InetSocketAddress target = (InetSocketAddress) remote;
        this.ctx = ctx;
        this.outer = promise;
        this.host = target.getHostString();
        this.port = target.getPort();
        this.in = Unpooled.buffer();
        ChannelPromise inner = ctx.newPromise();
        inner.addListener(this);
        timeout = ctx.executor().schedule(this, 30, TimeUnit.SECONDS);
        ctx.connect(RELAY, local, inner);
    }

    @Override
    public void operationComplete(ChannelFuture future) {
        if (!future.isSuccess()) {
            fail(future.cause() != null ? future.cause() : new ConnectException("Couldn't reach the Piuma proxy"));
        }
    }

    @Override
    public void run() {
        fail(new ConnectException("The proxy didn't answer in time"));
    }

    @Override
    public void channelActive(ChannelHandlerContext ctx) {
        if (done) {
            ctx.fireChannelActive();
            return;
        }
        step = 1;
        send(new byte[] {5, 1, 2});
    }

    @Override
    public void channelRead(ChannelHandlerContext ctx, Object msg) {
        if (done) {
            ctx.fireChannelRead(msg);
            return;
        }
        try {
            if (msg instanceof ByteBuf) {
                in.writeBytes((ByteBuf) msg);
            }
        } finally {
            ReferenceCountUtil.release(msg);
        }
        advance();
    }

    private void advance() {
        while (!done) {
            if (step == 1) {
                if (in.readableBytes() < 2) {
                    return;
                }
                if (in.readByte() != 5 || in.readByte() != 2) {
                    fail(new ConnectException("The Piuma proxy refused the login"));
                    return;
                }
                byte[] auth = new byte[3 + USER.length + TOKEN.length];
                auth[0] = 1;
                auth[1] = (byte) USER.length;
                System.arraycopy(USER, 0, auth, 2, USER.length);
                auth[2 + USER.length] = (byte) TOKEN.length;
                System.arraycopy(TOKEN, 0, auth, 3 + USER.length, TOKEN.length);
                step = 2;
                send(auth);
            } else if (step == 2) {
                if (in.readableBytes() < 2) {
                    return;
                }
                in.readByte();
                if (in.readByte() != 0) {
                    fail(new ConnectException("The Piuma proxy refused the login"));
                    return;
                }
                step = 3;
                send(request());
            } else {
                if (in.readableBytes() < 5) {
                    return;
                }
                int base = in.readerIndex();
                int rep = in.getByte(base + 1) & 0xff;
                int atyp = in.getByte(base + 3) & 0xff;
                int addr = atyp == 1 ? 4 : atyp == 4 ? 16 : atyp == 3 ? 1 + (in.getByte(base + 4) & 0xff) : -1;
                if (addr < 0) {
                    fail(new ConnectException("The proxy sent an invalid answer"));
                    return;
                }
                if (in.readableBytes() < 4 + addr + 2) {
                    return;
                }
                in.skipBytes(4 + addr + 2);
                if (rep != 0) {
                    fail(new ConnectException(reason(rep)));
                    return;
                }
                succeed();
            }
        }
    }

    private byte[] request() {
        byte[] ip = literal(host);
        byte[] name = host.getBytes(StandardCharsets.UTF_8);
        int len = ip != null ? ip.length : 1 + name.length;
        byte[] out = new byte[4 + len + 2];
        out[0] = 5;
        out[1] = 1;
        out[2] = 0;
        if (ip != null) {
            out[3] = (byte) (ip.length == 4 ? 1 : 4);
            System.arraycopy(ip, 0, out, 4, ip.length);
        } else {
            out[3] = 3;
            out[4] = (byte) name.length;
            System.arraycopy(name, 0, out, 5, name.length);
        }
        out[4 + len] = (byte) (port >> 8);
        out[5 + len] = (byte) port;
        return out;
    }

    static byte[] literal(String host) {
        boolean v4 = host.matches("\\d{1,3}(\\.\\d{1,3}){3}");
        boolean v6 = host.indexOf(':') >= 0;
        if (!v4 && !v6) {
            return null;
        }
        try {
            InetAddress a = InetAddress.getByName(host);
            return (a instanceof Inet4Address || a instanceof Inet6Address) ? a.getAddress() : null;
        } catch (Exception e) {
            return null;
        }
    }

    static String reason(int rep) {
        switch (rep) {
            case 2: return "The proxy doesn't allow this server";
            case 3: return "The proxy can't reach the network";
            case 4: return "The proxy can't reach this server";
            case 5: return "The server refused the connection through the proxy";
            case 6: return "The connection through the proxy timed out";
            default: return "The proxy couldn't connect to the server";
        }
    }

    private void send(byte[] bytes) {
        ctx.writeAndFlush(Unpooled.wrappedBuffer(bytes));
    }

    private void succeed() {
        done = true;
        timeout.cancel(false);
        outer.trySuccess();
        ctx.fireChannelActive();
        for (int i = 0; i < queued.size(); i += 2) {
            ctx.write(queued.get(i), (ChannelPromise) queued.get(i + 1));
        }
        queued.clear();
        ctx.flush();
        if (in.isReadable()) {
            ctx.fireChannelRead(in);
        } else {
            in.release();
        }
        in = null;
        ctx.pipeline().remove(this);
    }

    private void fail(Throwable cause) {
        if (done) {
            return;
        }
        done = true;
        if (timeout != null) {
            timeout.cancel(false);
        }
        if (in != null) {
            in.release();
            in = null;
        }
        for (int i = 0; i < queued.size(); i += 2) {
            ReferenceCountUtil.release(queued.get(i));
            ((ChannelPromise) queued.get(i + 1)).tryFailure(cause);
        }
        queued.clear();
        if (outer != null) {
            outer.tryFailure(cause);
        }
        if (ctx != null) {
            ctx.close();
        }
    }

    @Override
    public void write(ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
        if (done) {
            ctx.write(msg, promise);
        } else {
            queued.add(msg);
            queued.add(promise);
        }
    }

    @Override
    public void flush(ChannelHandlerContext ctx) {
        if (done) {
            ctx.flush();
        }
    }

    @Override
    public void channelInactive(ChannelHandlerContext ctx) {
        if (!done) {
            fail(new ConnectException("The proxy closed the connection"));
        }
        ctx.fireChannelInactive();
    }

    @Override
    public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
        if (!done) {
            fail(cause);
        } else {
            ctx.fireExceptionCaught(cause);
        }
    }
}
