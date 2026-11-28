import { describe, expect, it } from "vitest";
import type { ActivityEntry } from "../api/contract";
import { groupCounts, sentenceOf, spokenDuration, tileOf, type ActNames } from "./activity3";

const names: ActNames = {
  name: (id) => (id === "p" ? "Pixel phone" : id === "t" ? "MatePad tablet" : "a device"),
  sims: (id) => (id === "p" ? [{ slot: 0, label: "Personal" }, { slot: 1, label: "Work" }] : []),
};

const e = (kind: string, detail: Record<string, string> = {}, device: string | null = "p"): ActivityEntry => ({ id: 1, time: 0, device, kind, detail });
const text = (s: ReturnType<typeof sentenceOf>) => s.parts.map((p) => p.t).join("");

describe("activity sentences", () => {
  it("writes texts and calls from their facts, never their content", () => {
    const sent = sentenceOf(e("sms_sent", { name: "Maya Okafor", address: "+1 555 0142", sim: "0" }), names);
    expect(text(sent)).toBe("Texted Maya Okafor through Pixel phone");
    expect(sent.parts.find((p) => p.b)?.t).toBe("Maya Okafor");
    expect(sent.sub).toBe("From the Personal SIM");
    expect(sent.group).toBe("msg");
    const failed = sentenceOf(e("sms_failed", { name: "Maya Okafor" }), names);
    expect(failed.group).toBe("problem");
    expect(text(failed)).toBe("A text to Maya Okafor wasn’t sent");
    const missed = sentenceOf(e("call_missed", { name: "Daniel Reyes", number: "+1 555 0187" }), names);
    expect(text(missed)).toBe("Missed a call from Daniel Reyes");
    expect(missed.sub).toBe("It rang on Pixel phone and here");
    expect(sentenceOf(e("call_answered", { name: "Bright Smile Dental", seconds: "151" }), names).sub).toBe("2 min 31 s");
    expect(text(sentenceOf(e("call_outgoing", { number: "+1 555 0199", seconds: "60" }), names))).toBe("Called +1 555 0199 from Pixel phone");
    expect(text(sentenceOf(e("call_incoming", {}), names))).toBe("No caller ID called Pixel phone");
  });

  it("names files, sizes and screens", () => {
    const got = sentenceOf(e("files_received", { count: "3", bytes: "8600000", first_name: "a.jpg" }), names);
    expect(text(got)).toBe("Received 3 files from Pixel phone");
    expect(got.sub).toMatch(/MB$/);
    expect(text(sentenceOf(e("files_sent", { count: "1", first_name: "Plan.pdf" }), names))).toBe("Sent Plan.pdf to Pixel phone");
    expect(sentenceOf(e("files_failed", { count: "1", first_name: "x.zip" }), names).group).toBe("problem");
    const screen = sentenceOf(e("screen_viewed", { seconds: "360" }), names);
    expect(text(screen)).toBe("Showed Pixel phone’s screen for 6 minutes");
    expect(screen.sub).toMatch(/^Basic view/);
    expect(sentenceOf(e("screen_viewed", { seconds: "20", route: "full" }), names).sub).toBe("Full control");
    expect(text(sentenceOf(e("screen_viewed", { seconds: "20" }), names))).toBe("Showed Pixel phone’s screen for 1 minute");
  });

  it("handles connections, pairing, unknown kinds and a single SIM", () => {
    expect(sentenceOf(e("disconnected", { seconds: "3600" }), names).sub).toBe("Connected for 1 h");
    expect(text(sentenceOf(e("paired", { method: "code" }, "t"), names))).toBe("Paired with MatePad tablet");
    expect(text(sentenceOf(e("shell_thing", {}, null), names))).toBe("Shell thing");
    expect(sentenceOf(e("sms_sent", { name: "Mum", sim: "0" }, "t"), names).sub).toBeNull();
  });

  it("tiles and counts by group", () => {
    expect(tileOf("msg")).toBe("msg");
    expect(tileOf("problem")).toBe("warn");
    expect(tileOf("files")).toBe("device");
    const list = [sentenceOf(e("sms_sent"), names), sentenceOf(e("sms_failed"), names), sentenceOf(e("connected"), names)];
    expect(groupCounts(list)).toEqual({ all: 3, msg: 1, problem: 1, conn: 1 });
  });

  it("speaks durations", () => {
    expect(spokenDuration(45)).toBe("45 s");
    expect(spokenDuration(120)).toBe("2 min");
    expect(spokenDuration(4320)).toBe("1 h 12 min");
  });
});
