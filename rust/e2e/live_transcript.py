"""The same GPUI keyboard replay on Windows and the packaged Mac app, no audio."""


def exercise(command, wait):
    def reader(s):
        return s.get("transcriptView", {}).get("reader", {})

    command("page transcript")
    wait("Find is available before speech", lambda s: "findTranscript" in s.get("probes", {}))
    command("transcript-key find")
    wait("platform shortcut opens transcript Find", lambda s: reader(s).get("open") and "transcriptQuery" in s["probes"])
    command("transcript-query staging")
    wait("empty transcript has no results", lambda s: reader(s).get("result") == "No results")
    rows = ["STAGING." if index in (1, 16, 49) else f"Passage {index}." for index in range(55)]
    command("hear " + r"\n\n".join(rows))
    wait("Find indexes offscreen passages", lambda s: reader(s).get("result") == "1 of 3"
         and 0 < s["transcriptView"]["visible"] < 55)
    command("transcript-key shift-enter")
    wait("reverse wraps", lambda s: reader(s).get("result") == "3 of 3")
    command("transcript-key enter")
    wait("forward wraps", lambda s: reader(s).get("result") == "1 of 3")
    command("transcript-key enter")
    wait("second match highlighted", lambda s: reader(s).get("result") == "2 of 3")
    wait("target rows in view", lambda s: {"passage16", "passage17"} <= s["probes"].keys())
    command("transcript-drag 16 17")
    wait("select across rows", lambda s: reader(s).get("selected"))
    rows.extend(["Café [a].", "Next.", "Staging again.", "Done."])
    command("hear " + r"\n\n".join(rows))
    command("hear " + r"\n\n".join(rows))
    wait("incoming speech keeps the same match and counts four new lines once", lambda s:
         reader(s).get("result") == "2 of 4" and reader(s).get("new") == 4)
    command("transcript-key copy")
    wait("selection survives updates and copies words only", lambda s: s.get("transcriptClipboard") == "STAGING.\nPassage 17.")
    command("transcript-query CAFÉ [a].")
    wait("search treats punctuation literally and ignores case", lambda s: reader(s).get("result") == "1 of 1")
    command("transcript-key escape")
    wait("escape closes Find with last line available", lambda s: not reader(s).get("open")
         and "returnLive" in s["probes"])
    command("page meeting")
    wait("can leave the transcript", lambda s: s.get("page", "").lower() == "meeting")
