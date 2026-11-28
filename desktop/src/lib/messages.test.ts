import { describe, expect, it } from "vitest";
import type { CallRecord, SmsMessage, SmsThread } from "../api/contract";
import { conversation, failureWords, importing, initials, isPhoneNumber, looksLikeNumber, oneTimeCode, peopleFrom, rowView, searchSentence, sendLine, simLabel, suggest, threadName } from "./messages";

const NOW = new Date(2026, 10, 14, 22, 0, 0).getTime();
const at = (h: number, m: number, daysAgo = 0) => new Date(2026, 10, 14 - daysAgo, h, m).getTime();

function msg(over: Partial<SmsMessage> = {}): SmsMessage {
  return {
    source: "phone",
    id: "m1",
    seq: 1,
    thread: "t1",
    address: "+1 555 0142",
    contact_name: "Maya Okafor",
    direction: "incoming",
    body: "Hello",
    attachments: 0,
    kind: "sms",
    time: at(21, 44),
    read: true,
    status: "received",
    sim: 0,
    ...over,
  };
}

function thread(over: Partial<SmsThread> = {}): SmsThread {
  return { source: "phone", thread: "t1", addresses: ["+1 555 0142"], contact_name: "Maya Okafor", last: msg(), unread: 0, count: 1, match: null, ...over };
}

describe("messages", () => {
  it("names people and draws initials only for names", () => {
    expect(initials("Maya Okafor")).toBe("MO");
    expect(initials("Mum")).toBe("M");
    expect(initials("+1 555 0199")).toBe("");
    expect(initials(null)).toBe("");
    expect(threadName(thread({ contact_name: null, addresses: ["72000"] }))).toBe("72000");
    expect(threadName(thread())).toBe("Maya Okafor");
  });

  it("tells real numbers from short codes and sender names", () => {
    expect(isPhoneNumber("+1 555 0142")).toBe(true);
    expect(isPhoneNumber("72000")).toBe(false);
    expect(isPhoneNumber("BANK")).toBe(false);
    expect(isPhoneNumber("555 0142 77")).toBe(true);
  });

  it("writes a list row: time words, You: before your own, the matching message with a search", () => {
    expect(rowView(thread({ last: msg({ direction: "outgoing", body: "Yes, and  I’ll make\na bigger bowl." }) }), NOW)).toMatchObject({ time: "21:44", preview: "You: Yes, and I’ll make a bigger bowl." });
    expect(rowView(thread({ last: msg({ time: at(10, 0, 1) }) }), NOW).time).toBe("Yesterday");
    expect(rowView(thread({ last: msg({ time: at(10, 0, 3) }) }), NOW).time).toBe("Wed");
    const found = rowView(thread({ match: msg({ id: "m0", body: "Dinner at mine" }) }), NOW);
    expect(found.preview).toBe("Dinner at mine");
  });

  it("groups a conversation into days and runs, and finds your last message", () => {
    const list = conversation(
      [
        msg({ id: "a", time: at(20, 0, 1) }),
        msg({ id: "c", time: at(21, 0), direction: "outgoing" }),
        msg({ id: "b", time: at(20, 58) }),
        msg({ id: "d", time: at(21, 2), direction: "outgoing" }),
        msg({ id: "e", time: at(21, 5) }),
      ],
      NOW,
    );
    expect(list.map((b) => b.m.id)).toEqual(["a", "b", "c", "d", "e"]);
    expect(list.map((b) => b.day)).toEqual(["Yesterday", "Today", null, null, null]);
    expect(list.map((b) => b.end)).toEqual([true, true, false, true, true]);
    expect(list.filter((b) => b.lastOut).map((b) => b.m.id)).toEqual(["d"]);
  });

  it("says where a send is in plain words", () => {
    expect(sendLine("queued", null, "Pixel phone", 0).text).toBe("Waiting for Pixel phone");
    expect(sendLine("sending", null, "Pixel phone", 0).text).toBe("Sending from Pixel phone");
    expect(sendLine("sent", null, "Pixel phone", at(21, 45)).text).toBe("Sent 21:45");
    expect(sendLine("failed", "no service", "Pixel phone", 0).text).toBe("Not sent. No signal on Pixel phone.");
    expect(failureWords("the phone did not take the message within 60 s", "Pixel phone")).toBe("Pixel phone didn’t answer");
    expect(failureWords("generic failure", "Pixel phone")).toBe("Pixel phone couldn’t send it");
  });

  it("finds one-time codes next to the word code", () => {
    expect(oneTimeCode("Your verification code is 482913. It expires in 10 minutes.")).toBe("482913");
    expect(oneTimeCode("Your code: 4821")).toBe("4821");
    expect(oneTimeCode("See you at 1930")).toBeNull();
    expect(oneTimeCode("Code 123")).toBeNull();
    expect(oneTimeCode("Your code is 12.50 EUR")).toBeNull();
  });

  it("suggests people from the phone's messages and calls", () => {
    const calls: CallRecord[] = [{ source: "phone", id: "c1", seq: 1, number: "+1 555 0187", contact_name: "Daniel Reyes", kind: "missed", time: 1, duration_s: 0, sim: 1 }];
    const people = peopleFrom([thread(), thread({ thread: "t2", addresses: ["72000"], contact_name: null })], calls);
    expect(people.map((p) => p.name)).toEqual(["Maya Okafor", null, "Daniel Reyes"]);
    expect(suggest(people, "da").map((p) => p.name)).toEqual(["Daniel Reyes"]);
    expect(suggest(people, "0142").map((p) => p.name)).toEqual(["Maya Okafor"]);
    expect(suggest(people, "")).toHaveLength(2);
    expect(looksLikeNumber("+1 555 018")).toBe(true);
    expect(looksLikeNumber("da")).toBe(false);
  });

  it("names SIMs only on a phone with two", () => {
    const sims = [
      { slot: 0, label: "Personal" },
      { slot: 1, label: "Work" },
    ];
    expect(simLabel(sims, 1)).toBe("Work");
    expect(simLabel([sims[0]!], 0)).toBeNull();
    expect(simLabel(sims, null)).toBeNull();
  });

  it("writes the search sentence and infers the first import from bulk changes", () => {
    expect(searchSentence(1, " dinner ")).toBe("1 conversation with “dinner”");
    expect(searchSentence(0, "xy")).toBe("Nothing with “xy”. Search looks at names, numbers and the words in messages.");
    expect(importing([1000], 2000)).toBe(false);
    expect(importing([1000, 3000], 5000)).toBe(false);
    expect(importing([1000, 2000, 3000], 5000)).toBe(true);
    expect(importing([1000, 2000, 3000], 10_000)).toBe(false);
  });
});
