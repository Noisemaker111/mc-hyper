import java.io.*;
import java.net.*;
import java.nio.ByteBuffer;
import java.nio.channels.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

/** Loopback sockets, selectors, pipes, name lookup and interfaces, with the peers on their own threads. */
public class Net {
    static final StringBuilder out = new StringBuilder("R:");

    static void note(Object o) { out.append(o).append(' '); }

    /** Blocking `java.net` sockets: a server thread echoes lines until the client shuts its output. */
    static void sockets() throws Exception {
        try (ServerSocket server = new ServerSocket(0, 8, InetAddress.getByName("127.0.0.1"))) {
            Thread echo = new Thread(() -> {
                try (Socket peer = server.accept()) {
                    InputStream in = peer.getInputStream();
                    OutputStream to = peer.getOutputStream();
                    byte[] buf = new byte[4096];
                    for (int n; (n = in.read(buf)) >= 0; ) to.write(buf, 0, n);
                } catch (IOException e) { throw new UncheckedIOException(e); }
            });
            echo.start();
            try (Socket client = new Socket()) {
                client.setTcpNoDelay(true);
                client.setSoLinger(true, 3);
                client.connect(new InetSocketAddress("127.0.0.1", server.getLocalPort()), 5000);
                note(client.getTcpNoDelay() + "," + client.getSoLinger() + "," + client.isConnected());
                note(client.getInetAddress().getHostAddress() + "," + (client.getPort() == server.getLocalPort()));
                byte[] sent = new byte[200_000];
                new Random(7).nextBytes(sent);
                Thread writer = new Thread(() -> {
                    try { client.getOutputStream().write(sent); client.shutdownOutput(); }
                    catch (IOException e) { throw new UncheckedIOException(e); }
                });
                writer.start();
                byte[] got = client.getInputStream().readAllBytes();
                writer.join();
                note(got.length + "," + Arrays.equals(sent, got));
            }
            echo.join();
            server.setSoTimeout(30);
            try { server.accept(); note("accepted"); } catch (SocketTimeoutException e) { note("accept-timeout"); }
        }
        try (ServerSocket taken = new ServerSocket(0); ServerSocket again = new ServerSocket()) {
            try { again.bind(new InetSocketAddress(taken.getLocalPort())); note("bound"); }
            catch (BindException e) { note("BindException"); }
        }
        int closed;
        try (ServerSocket gone = new ServerSocket(0)) { closed = gone.getLocalPort(); }
        try (Socket refused = new Socket("127.0.0.1", closed)) { note("connected"); }
        catch (ConnectException e) { note("ConnectException"); }
        // closing a socket wakes the thread blocked accepting on it
        ServerSocket stuck = new ServerSocket(0);
        String[] woke = new String[1];
        Thread acceptor = new Thread(() -> {
            try { stuck.accept(); woke[0] = "accepted"; } catch (IOException e) { woke[0] = e.getClass().getSimpleName(); }
        });
        acceptor.start();
        Thread.sleep(20);
        stuck.close();
        acceptor.join();
        note(woke[0]);
    }

    /** Non-blocking channels on a selector, as Netty drives them. */
    static void selector() throws Exception {
        try (Selector selector = Selector.open(); ServerSocketChannel server = ServerSocketChannel.open()) {
            server.bind(new InetSocketAddress(InetAddress.getLoopbackAddress(), 0));
            server.configureBlocking(false);
            server.register(selector, SelectionKey.OP_ACCEPT);
            note(selector.selectNow());
            InetSocketAddress at = (InetSocketAddress) server.getLocalAddress();
            Thread client = new Thread(() -> {
                try (SocketChannel c = SocketChannel.open(at)) {
                    c.write(new ByteBuffer[] {ByteBuffer.wrap("hello ".getBytes()), ByteBuffer.wrap("selector".getBytes())});
                    c.shutdownOutput();
                    ByteBuffer reply = ByteBuffer.allocate(64);
                    while (c.read(reply) >= 0) { }
                    note("reply=" + new String(reply.array(), 0, reply.position(), StandardCharsets.US_ASCII));
                } catch (IOException e) { throw new UncheckedIOException(e); }
            });
            client.start();
            ByteBuffer in = ByteBuffer.allocateDirect(64);
            boolean done = false;
            while (!done) {
                selector.select();
                for (Iterator<SelectionKey> it = selector.selectedKeys().iterator(); it.hasNext(); ) {
                    SelectionKey key = it.next();
                    it.remove();
                    if (key.isAcceptable()) {
                        SocketChannel peer = server.accept();
                        peer.configureBlocking(false);
                        peer.register(selector, SelectionKey.OP_READ);
                    } else {
                        SocketChannel peer = (SocketChannel) key.channel();
                        if (peer.read(in) < 0) {
                            in.flip();
                            byte[] text = new byte[in.remaining()];
                            in.get(text);
                            peer.write(ByteBuffer.wrap(new String(text).toUpperCase().getBytes()));
                            peer.close();
                            done = true;
                        }
                    }
                }
            }
            client.join();
            Thread waker = new Thread(selector::wakeup);
            waker.start();
            note(selector.select());
            waker.join();
            note(selector.select(10));
        }
        Pipe pipe = Pipe.open();
        pipe.sink().write(ByteBuffer.wrap(new byte[] {1, 2, 3}));
        ByteBuffer got = ByteBuffer.allocate(8);
        note(pipe.source().read(got) + ":" + got.get(2));
        pipe.sink().close();
        note(pipe.source().read(got));
        pipe.source().close();
    }

    /** Multicast interface and membership, as LAN discovery uses them (Minecraft's server list joins 224.0.2.60). */
    static void multicast() throws Exception {
        try (java.net.MulticastSocket socket = new java.net.MulticastSocket(0)) {
            var group = new java.net.InetSocketAddress(InetAddress.getByName("224.0.2.60"), 0);
            socket.joinGroup(group, null);
            socket.leaveGroup(group, null);
            note("joined");
            try { socket.leaveGroup(group, null); note("left-twice"); } catch (java.io.IOException e) { note("not-member"); }
        }
        try (DatagramChannel channel = DatagramChannel.open(java.net.StandardProtocolFamily.INET)) {
            var loopback = java.net.NetworkInterface.getByName("lo");
            channel.setOption(java.net.StandardSocketOptions.IP_MULTICAST_IF, loopback);
            note(channel.getOption(java.net.StandardSocketOptions.IP_MULTICAST_IF).getName());
            var key = channel.join(InetAddress.getByName("225.4.5.6"), loopback);
            key.block(InetAddress.getByName("127.0.0.9")).unblock(InetAddress.getByName("127.0.0.9"));
            key.drop();
            note(key.isValid());
        }
    }

    /** UDP through both APIs, over loopback. */
    static void datagrams() throws Exception {
        InetAddress local = InetAddress.getByName("127.0.0.1");
        try (DatagramSocket a = new DatagramSocket(0, local); DatagramSocket b = new DatagramSocket(0, local)) {
            a.setSoTimeout(30);
            try { a.receive(new DatagramPacket(new byte[8], 8)); note("received"); }
            catch (SocketTimeoutException e) { note("receive-timeout"); }
            b.send(new DatagramPacket("ping".getBytes(), 4, a.getLocalSocketAddress()));
            DatagramPacket got = new DatagramPacket(new byte[64], 64);
            a.receive(got);
            note(new String(got.getData(), 0, got.getLength()) + "," + got.getAddress().getHostAddress() + "," + (got.getPort() == b.getLocalPort()));
        }
        try (DatagramChannel a = DatagramChannel.open(); DatagramChannel b = DatagramChannel.open()) {
            a.bind(new InetSocketAddress(InetAddress.getByName("::1"), 0));
            a.configureBlocking(false);
            ByteBuffer in = ByteBuffer.allocateDirect(16);
            note(a.receive(in));
            b.connect(a.getLocalAddress());
            note(b.write(ByteBuffer.wrap(new byte[] {4, 5, 6})));
            SocketAddress from;
            while ((from = a.receive(in)) == null) Thread.sleep(1);
            note(in.position() + "," + in.get(2) + "," + (((InetSocketAddress) from).getPort() == ((InetSocketAddress) b.getLocalAddress()).getPort()));
            b.disconnect();
            note(b.isConnected() + "," + b.send(ByteBuffer.wrap(new byte[] {7}), a.getLocalAddress()));
        }
    }

    static void names() throws Exception {
        note(InetAddress.getByName("127.0.0.1").isLoopbackAddress());
        note(InetAddress.getByName("::1").isLoopbackAddress());
        note(Arrays.toString(InetAddress.getByName("localhost").getAddress()));
        note(InetAddress.getLocalHost().getHostName().length() > 0);
        try { InetAddress.getByName("no-such-host.invalid"); note("resolved"); }
        catch (UnknownHostException e) { note("UnknownHostException"); }
        List<String> names = new ArrayList<>();
        for (NetworkInterface nic : Collections.list(NetworkInterface.getNetworkInterfaces())) {
            if (!nic.isLoopback()) continue;
            names.add(nic.getName() + "," + nic.getIndex() + "," + nic.isUp() + "," + nic.getMTU());
            for (InterfaceAddress a : nic.getInterfaceAddresses()) names.add(a.getAddress().getHostAddress() + "/" + a.getNetworkPrefixLength());
            note(NetworkInterface.getByName(nic.getName()).getIndex() == nic.getIndex());
        }
        Collections.sort(names);
        note(names);
        note(NetworkInterface.getByInetAddress(InetAddress.getByName("127.0.0.1")).getName());
    }

    public static void main(String[] args) throws Exception {
        sockets();
        selector();
        datagrams();
        multicast();
        names();
        throw new RuntimeException(out.toString());
    }
}
