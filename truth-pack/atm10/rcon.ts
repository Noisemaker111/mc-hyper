// RCON as the game speaks it. A long answer comes in pieces of 4096 characters.
import { connect, type Socket } from "node:net";

export class Rcon {
  private buffer = Buffer.alloc(0);
  private waiting: { answer: (s: string) => void; fail: (e: Error) => void; said: string } | undefined;
  private constructor(private socket: Socket) {
    socket.on("data", (d) => this.read(d));
    socket.on("close", () => this.waiting?.fail(new Error("the server closed RCON")));
    socket.on("error", (e) => this.waiting?.fail(e));
  }
  static async open(port: number, password: string): Promise<Rcon> {
    const socket = connect(port, "127.0.0.1");
    await new Promise<void>((done, fail) => socket.once("connect", done).once("error", fail));
    const rcon = new Rcon(socket);
    await rcon.send(3, password);
    return rcon;
  }
  private read(data: Buffer) {
    this.buffer = Buffer.concat([this.buffer, data]);
    while (this.buffer.length >= 4 && this.buffer.length >= 4 + this.buffer.readInt32LE(0)) {
      const length = this.buffer.readInt32LE(0), body = this.buffer.toString("utf8", 12, 2 + length);
      this.buffer = this.buffer.subarray(4 + length);
      const w = this.waiting;
      if (!w) continue;
      w.said += body;
      if (body.length !== 4096) (this.waiting = undefined), w.answer(w.said);
    }
  }
  private send(type: number, body: string): Promise<string> {
    const text = Buffer.from(body), packet = Buffer.alloc(14 + text.length);
    packet.writeInt32LE(10 + text.length, 0);
    packet.writeInt32LE(1, 4);
    packet.writeInt32LE(type, 8);
    text.copy(packet, 12);
    return new Promise((answer, fail) => {
      // A command that never answers is a server that hangs.
      const late = setTimeout(() => fail(new Error(`no answer in 120 s to: ${body}`)), 120_000);
      this.waiting = { said: "", answer: (s) => (clearTimeout(late), answer(s)), fail: (e) => (clearTimeout(late), fail(e)) };
      this.socket.write(packet);
    });
  }
  command = (line: string) => this.send(2, line);
  close = () => this.socket.destroy();
}
