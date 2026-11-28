import { describe, expect, it } from "vitest";
import type { CallRecord, SmsThread } from "../api/contract";
import { browserCallAudio, type CallAudioView } from "../api/shell";
import { callDuration, callerName, callSoundState, heardOn, canDial, canRouteSound, cleanDial, dialSuggestions, isDialable, kindLine, knownPeople, lineCallFor, mainCall, simWords } from "./calls";

const rec = (over: Partial<CallRecord>): CallRecord => ({ source: "p", id: "c", seq: 1, number: "+1 555 0142", contact_name: "Maya Okafor", kind: "incoming", time: 0, duration_s: 0, sim: 0, ...over });

describe("call history rows", () => {
  it("says what kind of call it was, with its length", () => {
    expect(kindLine(rec({ kind: "missed" }))).toEqual({ icon: "missed", text: "Missed", missed: true });
    expect(kindLine(rec({ kind: "declined" })).text).toBe("Declined");
    expect(kindLine(rec({ kind: "incoming", duration_s: 151 })).text).toBe("Incoming · 2:31");
    expect(kindLine(rec({ kind: "outgoing", duration_s: 768 })).text).toBe("Outgoing · 12:48");
    expect(kindLine(rec({ kind: "outgoing", duration_s: 3725 })).text).toBe("Outgoing · 1:02:05");
    expect(kindLine(rec({ kind: "incoming", duration_s: 0 })).text).toBe("Incoming");
  });

  it("names the caller, or says the number is hidden", () => {
    expect(callerName("Maya Okafor", "+1 555 0142")).toBe("Maya Okafor");
    expect(callerName(null, "+1 555 0199")).toBe("+1 555 0199");
    expect(callerName("  ", null)).toBe("No caller ID");
  });

  it("offers Text and Call only for real numbers", () => {
    expect(isDialable("+1 555 0142")).toBe(true);
    expect(isDialable("0501234567")).toBe(true);
    expect(isDialable("72000")).toBe(false);
    expect(isDialable("Bright Smile")).toBe(false);
    expect(isDialable(null)).toBe(false);
  });
});

describe("the dial pad", () => {
  const threads = [{ contact_name: "Mum", last: { address: "+1 555 0123" } }] as unknown as SmsThread[];
  const people = knownPeople([rec({}), rec({ contact_name: "Daniel Reyes", number: "+1 555 0187" }), rec({ contact_name: null, number: "+1 555 0199" }), rec({ contact_name: "Bank", number: "72000" })], threads);

  it("knows the people of the call log and the texts, once each, with a real number", () => {
    expect(people.map((p) => p.name)).toEqual(["Maya Okafor", "Daniel Reyes", "Mum"]);
  });

  it("suggests up to two people for two or more typed digits, or for a name", () => {
    expect(dialSuggestions("5", people)).toEqual([]);
    expect(dialSuggestions("555 01", people).map((p) => p.name)).toEqual(["Maya Okafor", "Daniel Reyes"]);
    expect(dialSuggestions("0187", people).map((p) => p.name)).toEqual(["Daniel Reyes"]);
    expect(dialSuggestions("+15550187", people)).toEqual([]);
    expect(dialSuggestions("da", people).map((p) => p.name)).toEqual(["Daniel Reyes"]);
  });

  it("calls a number of three digits or more, and keeps only what a number holds", () => {
    expect(canDial("12")).toBe(false);
    expect(canDial("+1 555")).toBe(true);
    expect(canDial("maya")).toBe(false);
    expect(cleanDial("+1 (555) 01a42#")).toBe("+1 (555) 0142#");
  });
});

describe("calls in progress", () => {
  it("shows a ringing call first, then the one in progress", () => {
    const active = { state: "active", id: "a" } as never;
    const ringing = { state: "ringing", id: "r" } as never;
    expect(mainCall([active, ringing])?.id).toBe("r");
    expect(mainCall([active])?.id).toBe("a");
    expect(mainCall([])).toBeNull();
  });

  it("counts from when the call connected", () => {
    expect(callDuration({ connected_at: 1000 }, 1000 + 187_000)).toBe("3:07");
    expect(callDuration({ connected_at: null }, 5)).toBe("");
  });

  it("names a SIM only when the phone has two", () => {
    const two = [
      { slot: 0, label: "Personal" },
      { slot: 1, label: "Work" },
    ];
    expect(simWords(two, 1)).toBe("Work SIM");
    expect(simWords([two[0]!], 0)).toBeNull();
    expect(simWords(two, null)).toBeNull();
  });
});

describe("call sound on this PC", () => {
  const phone = "phone-1";
  const view = (over: Partial<CallAudioView>): CallAudioView => ({ ...browserCallAudio("setup-2"), ...over });

  it("is unknown until the phone-line part says something", () => {
    expect(callSoundState(null, phone, "Pixel phone").state).toBe("loading");
    expect(callSoundState(view({ running: false, problem: null }), phone, "Pixel phone").state).toBe("loading");
  });

  it("walks the two setup steps: a phone line to appear, then Windows' permission", () => {
    expect(callSoundState(view({ phones: [] }), phone, "Pixel phone")).toEqual({ state: "setup-1" });
    expect(callSoundState(view({}), phone, "Pixel phone")).toEqual({ state: "setup-2", phoneId: "fake-pixel", reason: null });
    const denied = view({ phones: [{ ...view({}).phones[0]!, state: "access_denied", last_error: "Phone Link takes this phone’s calls." }] });
    expect(callSoundState(denied, phone, "Pixel phone")).toMatchObject({ state: "setup-2", reason: "Phone Link takes this phone’s calls." });
  });

  it("is ready once a line is chosen, and remembers Not now", () => {
    const ready = view({ lines: { [phone]: "fake-pixel" }, phones: [{ ...view({}).phones[0]!, state: "connected" }] });
    expect(callSoundState(ready, phone, "Pixel phone")).toEqual({ state: "ready", phoneId: "fake-pixel", connected: true });
    expect(callSoundState(view({ declined: [phone] }), phone, "Pixel phone")).toEqual({ state: "declined" });
  });

  it("says why this PC cannot carry the sound", () => {
    expect(callSoundState(view({ running: false, problem: "No Bluetooth." }), phone, "Pixel phone")).toEqual({ state: "none", reason: "No Bluetooth." });
  });

  it("matches a hub call to its phone-line call by the number's digits", () => {
    const calls = { "fake-pixel": [{ id: "L1", phone_id: "fake-pixel", status: "talking", direction: "incoming", number: "+15550142", name: null, audio: "pc", muted: false } as const] };
    const v = view({ calls: { "fake-pixel": [...calls["fake-pixel"]] } });
    expect(lineCallFor(v, "fake-pixel", "+1 555 0142")?.id).toBe("L1");
    expect(lineCallFor(v, "fake-pixel", null)?.id).toBe("L1");
    expect(lineCallFor(v, null, "+1 555 0142")).toBeNull();
  });

  it("offers Hear it on only when the line carries the call and may route its sound", () => {
    const v = view({ phones: [{ ...view({}).phones[0]!, state: "connected" }] });
    expect(canRouteSound(v, { state: "ready", phoneId: "fake-pixel", connected: true })).toBe(true);
    expect(canRouteSound(v, { state: "declined" })).toBe(false);
    const denied = view({ phones: [{ ...view({}).phones[0]!, state: "connected", audio_routing: "denied" }] });
    expect(canRouteSound(denied, { state: "ready", phoneId: "fake-pixel", connected: true })).toBe(false);
  });
});

describe("where the sound is", () => {
  it("follows the phone line, else this PC once a ready line answered, else the phone", () => {
    const ready = { state: "ready", phoneId: "x", connected: true } as const;
    const line = { audio: "phone" } as never;
    expect(heardOn(ready, line, { state: "active" })).toBe("phone");
    expect(heardOn(ready, null, { state: "active" })).toBe("pc");
    expect(heardOn(ready, null, { state: "ringing" })).toBe("phone");
    expect(heardOn({ state: "declined" }, null, { state: "active" })).toBe("phone");
  });
});
