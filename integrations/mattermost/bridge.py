"""Private one-owner Mattermost pilot. The local engine owns every turn."""
import argparse
import difflib
import hashlib
import itertools
import json
import os
import re
from pathlib import Path
import secrets
import sqlite3
import subprocess
import sys
import time
import tempfile

import addressing
import assignment
import projects
import sources
import steps
import fresh
import successor
from transport import Blocked, Channel, InvalidPost, identifier


TOOL_WARNING = "Ein Werkzeug ist fehlgeschlagen. Die Prüfung kann dadurch unvollständig sein."
TALLY_HELP = "`!glad tally` zeigt Beiträge und Verbrauch je Profil für alle Räume, `!glad tally 30` für die letzten 30 Tage."

# One command per line. New commands get a line in their group, never another sentence.
MANUAL = [
    ("Neu beginnen (im Kanal)", [
        ("issue URL Frage", "öffentliches GitHub-Issue oder Pull Request als Quelle vor dem Start prüfen"),
        ("chat Frage", "A und B antworten nacheinander"),
        ("solo Frage", "nur A bekommt deinen Text"),
        ("brainstorm Thema", "Ideen sammeln"),
        ("review Vorschlag", "unabhängig bewerten lassen, verdeckt bis zum Aufdecken"),
        ("groups", "gespeicherte Gruppen anzeigen und starten"),
        ("group NAME | Frage", "mit einer gespeicherten Gruppe neu beginnen"),
    ]),
    ("Fragen und antworten (im Thread)", [
        ("next Frage", "alle antworten. In Gesprächskanälen genügt der Text allein"),
        ("a Frage", "nur A fragen"),
        ("b Frage", "nur B fragen"),
        ("c Frage", "nur C fragen, ebenso D bis H"),
        ("@A Frage", "mit Platz oder Name ansprechen"),
        ("name B Skeptiker", "Platz B umbenennen, der Verlauf bleibt"),
        ("wechsel NAME", "Vorschau mit neuer Gruppe und bisherigem Verlauf im selben Thread"),
        ("d20 Frage", "Reihenfolge auswürfeln"),
        ("order reihum", "Reihenfolge ab jetzt, auch `gleichzeitig` oder `w20`"),
        ("reveal", "verdeckte Antworten gemeinsam aufdecken, mit Einzelurteilen bei 2 bis 20 Kriterien in eigenen Zeilen"),
        ("reveal teil", "fehlende Antworten nach Bestätigung endgültig auslassen"),
        ("add Text", "laufende Antworten ergänzen, `add B Text` nur B"),
        ("correct Text", "Korrektur für später vormerken"),
    ]),
    ("Steuern und nachsehen", [
        ("status", "Stand, Reihenfolge und Kontext je Platz"),
        ("neu", "neue Antworten seit dem letzten Lesen und offene Punkte"),
        ("highlights", "Fragen, Einwände, Vorschläge und Wiederholungen"),
        ("vergleich", "Änderungen gegenüber dem vorherigen Stand"),
        ("mehr 20", "20 Antworten mehr"),
        ("mehr 24h", "24 Stunden mehr"),
        ("pause", "Gespräch anhalten"),
        ("resume", "Gespräch fortsetzen"),
        ("unrequest", "offene Einzelanfrage zurückziehen"),
        ("interrupt", "nur diese Runde abbrechen"),
        ("stop", "Gespräch beenden"),
        ("board", "Übersicht im Kanal anzeigen oder verschieben"),
        ("board off", "Übersicht beenden"),
        ("inbox", "fällige Punkte und Beschlüsse zuerst, dazu offene Punkte, fertige Bewertungen und Aufträge"),
        ("waiting", "offene Punkte, Schritte, fertige Bewertungen und Aufträge in diesem Thread"),
        ("tally 30", "Beiträge und Verbrauch je Profil, letzte 30 Tage"),
        ("context", "freigegebene Quellen"),
        ("defaults", "Profile und Grenzen für neue Gespräche"),
        ("readers", "Mitlesende nach einer Änderung bestätigen"),
        ("help all", "alle Befehle anzeigen"),
    ]),
    ("Aussagen prüfen", [
        ("quote B 2.1", "Absatz auswählen, `quote + 1.1` stellt eine Gegenposition dazu"),
        ("quote A 1.1", "A zu Antwort 1, Absatz 1 befragen, auch wenn sie von A stammt"),
        ("punkte", "alle Punkte mit Auszug, Stand, früheren Ablehnungen und fehlenden Stellen anzeigen"),
        ("ask P1 P3 | Frage", "bis zu fünf offene Punkte an A, auch ohne Frage. Für B mit ask B P1 P3 beginnen"),
        ("ask Frage", "den gewählten Absatz prüfen lassen"),
        ("fresh Frage", "den gewählten Absatz von einem neuen Modell prüfen lassen"),
        ("recheck P2 kriterium Text", "Punkt erneut prüfen, auch mit `frage` oder `material`"),
        ("defer P1 | Grund", "Punkt vertagen"),
        ("defer P1 bis 15.01.2027 | Grund", "Punkt mit Wiedervorlage vertagen"),
        ("decide Beschluss bis 2027-01-15 | Beleg", "mit Wiedervorlage abschließen"),
        ("revisit 15.01.2027", "Wiedervorlage für den Beschluss ändern"),
        ("revisit ohne", "Wiedervorlage löschen"),
    ]),
    ("Entscheiden", [
        ("step start B", "Forseti führt dich Frage für Frage zur Entscheidung"),
        ("step 1", "Nummer oder eigener Text. Im Gespräch genügt die Nummer, ok oder ja für die Empfehlung, nein nur als Option"),
        ("step stop", "Entscheidungsschritte beenden, im Gespräch genügt stop"),
        ("forseti A", "Einigkeit, Widerspruch und Lücken zusammenfassen"),
        ("forseti fresh A", "dasselbe mit einem neuen Moderator"),
        ("guide Vorlage", "nächster Schritt der Vorlage"),
        ("decide Beschluss | Beleg", "Thema abschließen"),
        ("why", "Verlauf und Gründe"),
        ("adr P1 P2", "Entwurf aus den gewählten Punkten, ohne Datei"),
        ("export", "ausführliches Protokoll zum Beschluss hier veröffentlichen"),
        ("export lesbar", "Lesefassung ohne interne Kennungen veröffentlichen"),
        ("weiter", "verknüpfte Gespräche anzeigen"),
        ("weiter Frage", "Folgegespräch zum Beschluss, danach `weiter ja` oder `weiter nein`"),
    ]),
    ("Plan von Forseti (im Kanal)", [
        ("advice B Ziel | Frage", "Ablauf, Rollen und Leitfrage vorschlagen lassen"),
        ("clarify Antwort", "Rückfrage von Forseti beantworten"),
        ("adopt", "Gespräch nach diesem Plan starten"),
    ]),
]
MANUAL_CODE = [
    ("Über Code sprechen", [
        ("repos", "freigegebene Projekte wählen"),
        ("group-review NAME Gruppe | Frage", "Projekt mit gespeicherter Gruppe prüfen"),
        ("source NAME --issue URL Frage", "GitHub-Issue oder Pull Request im Review mitgeben"),
        ("source NAME Frage", "Projekt unabhängig prüfen"),
        ("source NAME --base main Frage", "Änderung seit `main` prüfen, Warnung vor möglichen Zugangsdaten beachten"),
        ("source NAME --test Frage", "vorher den freigegebenen Projekttest laufen lassen"),
        ("source NAME --template Diagnosis Frage", "mögliche Ursachen unabhängig prüfen"),
        ('source NAME --template "Requirements and rules" Frage', "Anforderungen und Projektregeln getrennt prüfen"),
    ]),
    ("Änderungen beauftragen (im Git-Thread)", [
        ("work Codex implementiert, Claude prüft", "Auftrag entwerfen, ✅ gibt ihn frei"),
        ("fix rot-grün Auftrag", "Projekttest auch auf der Basis mit den geänderten Tests ausführen"),
        ("work --template NAME Auftrag", "Kriterien aus einer Vorlage, `--criteria TEXT` hat Vorrang"),
        ("fix Auftrag", "direkte Korrektur ohne Beschluss"),
        ("work", "Stand des Auftrags mit aktuellem Schritt und Dauer"),
        ("work accept | Grund", "Diff ansehen und mit ✅ abnehmen, der Grund ist freiwillig"),
        ("work answer Text", "Rückfrage im selben Thread beantworten und mit einem weiteren Aufruf fortfahren"),
        ("work stop", "ablehnen oder beenden"),
        ("work adopt", "abgenommene Arbeit als Branch übernehmen"),
    ]),
]


ALIASES = {"w20", "extend", "continue", "mention", "stell", "stelle", *addressing.SEATS}
CARD_REPLIES = {"pick", "start", "refresh", "back", "cancel", "retry", "adjust", "drop",
                "confirm", "reject", "fixed", "flag", "original", "argument", "discard"}
HIDDEN = {"link", "repo", "project", "invite", "share", "withdraw", "grant", "release",
          "watch", "read", "unwatch"}
COMMANDS = {cmd.split()[0].lower() for _, rows in MANUAL + MANUAL_CODE for cmd, _ in rows}
KNOWN = COMMANDS | ALIASES | CARD_REPLIES | HIDDEN


POINT_STATUS = {"open": "offen", "deferred": "vertagt", "confirmed": "bestätigt", "rejected": "verworfen", "fixed": "behoben"}
HIGHLIGHTS = {"Question": "Frage", "Objection": "Einwand", "Proposal": "Vorschlag", "Repeated": "Wiederholung",
              "State": "Stand", "Agreement": "Einigkeit", "Disagreement": "Widerspruch", "Gap": "Lücke",
              "No reply": "Keine Antwort", "Standstill": "Stillstand", "Uncertain": "Unsicher", "Decide": "Entscheidung",
              "Criterion": "Kriterium", "Recommended": "Empfehlung", "Not usable": "Nicht verwertbar",
              "Basis": "Grundlage", "Missing fact": "Fehlender Beleg", "Blocks": "Blockiert", "Back to you": "Zurück an dich"}


DATE_HINT = "Bitte heute oder ein späteres Datum wählen, zum Beispiel 15.01.2030 oder 2030-01-15."


def iso_day(text):
    day = re.fullmatch(r"(\d{1,2})\.(\d{1,2})\.(\d{4})", text)
    return f"{day[3]}-{day[2]:0>2}-{day[1]:0>2}" if day else text


def place_note(text):
    label, sep, reason = text.partition(": ")
    label = label.replace("place not found in this commit", "Stelle in diesem Commit nicht gefunden")
    return label.replace("earlier rejected as P", "früher verworfen als P") + sep + reason


def revisit_label(item):
    if not item.get("revisit"):
        return ""
    return (" · fällig am " if item.get("due") else " · Wiedervorlage am ") + item["revisit"]


def german_record(report):
    """Translate record labels. Leave the quoted evidence and answers intact."""
    labels = {
        **POINT_STATUS, "Revisit": "Wiedervorlage", "Owner": "Verantwortlich", "Objection": "Einwand", "Acceptance": "Abnahme",
        "No answer (missing)": "Antwort fehlt", "No answer (passed)": "Ausgelassen", "Session compacted": "Sitzung gekürzt",
        "Criterion verdicts": "Urteile je Kriterium", "Assignment criterion verdicts": "Urteile je Auftragskriterium",
        "Criterion": "Kriterium", "Supplement": "Ergänzung", "No response recorded.": "Keine Antwort erfasst.",
        "Supplement omitted from reader copy.": "Ergänzung in der Lesefassung ausgelassen.",
        "Last check used an argument, not the commit": "Die letzte Prüfung bezog sich nur auf das Argument.",
        "Decision record": "Beschlussprotokoll", "Question": "Frage", "Decision": "Beschluss", "Evidence": "Belege",
        "Architecture decision record (draft)": "Entscheidungsprotokoll (Entwurf)",
        "Evidence as recorded by the decision maker": "Festgehaltene Belege", "No project revision": "Kein Projektstand",
        "Decision owner (declared)": "Entscheidung durch", "Scope": "Umfang", "Remaining objection": "Offener Einwand",
        "Follow-up": "Nächster Schritt", "Acceptance criteria": "Abnahmekriterien", "Review record": "Prüfverlauf",
        "Rationale": "Begründung", "Consequences and follow-up": "Folgen und nächste Schritte", "Dissent": "Widerspruch",
        "Options to evaluate": "Zu prüfende Möglichkeiten", "Open questions": "Offene Fragen",
        "Evidence and objections": "Belege und Einwände", "Reviewer response": "Antwort der prüfenden Person",
        "Pending human decision": "Entscheidung steht aus", "Unassigned": "Nicht zugewiesen", "Pending": "Ausstehend",
        "To evaluate": "Noch zu prüfen", "No unresolved points in this selection.": "Keine offenen Punkte in der Auswahl.",
        "See individual points. Overall dissent has not been recorded.": "Siehe einzelne Punkte. Kein übergreifender Einwand erfasst.",
        "Shared question": "Gemeinsame Frage", "Speaking order": "Reihenfolge", "Answer": "Antwort",
        "Follow-up question": "Rückfrage", "Current assessment": "Aktuelle Bewertung", "Perspective": "Rolle",
        "Sources for this message only": "Quellen nur für diese Nachricht",
        "Room sources from this turn": "Quellen ab dieser Antwort", "Coverage": "Prüfumfang",
        "Unshared exchange omitted.": "Privater Austausch ausgelassen.",
        "No changes to the recorded fields.": "Keine Änderungen an den erfassten Angaben.",
        "No overall objection recorded. See individual findings for disagreements.": "Kein übergreifender Einwand erfasst. Siehe einzelne Befunde.",
        "Source files and private notes are not attached. Check cited evidence before relying on it.":
            "Quelldateien und private Notizen sind nicht enthalten. Bitte die zitierten Belege prüfen.",
        "Isolation: trusted local account, separate Git clones, no sandbox.":
            "Trennung: vertrauenswürdiges lokales Konto, getrennte Git-Klone, keine Sandbox.",
    }
    def translate(line):
        prefix = line[:len(line) - len(line.lstrip("# "))]
        if line.startswith((" ", "-", "+")):
            return line
        value = line[len(prefix):]
        if value.startswith(("place not found in this commit", "earlier rejected as P")):
            return prefix + place_note(value)
        if value.startswith("Revisit "):
            return prefix + "Wiedervorlage am " + value[8:]
        if value in labels:
            return prefix + labels[value]
        if value.endswith(" changed"):
            field = value[:-8]
            return labels.get(field, field.replace(" evidence", " Belege").replace(" objection", " Einwand")) + " geändert"
        if re.fullmatch(r"P[0-9]+ · [a-z]+", value):
            point, status = value.split(" · ")
            return prefix + point + " · " + POINT_STATUS.get(status, status)
        if value.startswith("Answer · Turn "):
            return value.replace("Answer · Turn ", "Antwort · Beitrag ").replace(" · paragraph ", " · Absatz ")
        if value.startswith("Owner addition · Turn "):
            _, turn, seat, state = value.split(" · ")
            return f"Ergänzung · Antwort {turn[5:]} · {seat} · {ADDITION.get(state, state)}"
        for key, title in (("Room question to", "Frage an"), ("Question about", "Frage zu"),
                           ("Quoted from", "Zitat von"), ("Source", "Quelle"), ("Opposing source", "Gegenposition"),
                           ("Evidence basis", "Grundlage"), ("Unresolved when decided", "Beim Beschluss offen"),
                           ("Assessment", "Bewertung"), ("Current assessment", "Aktuelle Bewertung"),
                           ("Earlier assessment", "Frühere Bewertung"), ("Coverage", "Prüfumfang"),
                           ("Decision", "Beschluss"), ("Room", "Raum"), ("Reviewer", "Prüfer"), ("Seat", "Platz"),
                           ("Previous", "Vorher"), ("Current", "Jetzt"), ("Earlier only", "Nur vorher"),
                           ("Current only", "Nur jetzt"), ("Evidence revision", "Stand der Belege")):
            if value.startswith(key + " "):
                value = title + value[len(key):]
                break
        return prefix + (value.replace(" · Turn ", " · Antwort ").replace(" at ", " bei ").replace(" · revision ", " · Stand ")
                         .replace(" · paragraph ", " · Absatz ").replace(" · basis ", " · Grundlage ")
                         .replace("(room revision)", "(Stand des Raums)").replace("Reviewer ", "Prüfer "))
    report = re.sub(r"(?m)^(## Criterion verdicts|Assignment criterion verdicts)\n\n((?:    .+\n)+)",
                    lambda m: m[1]+"\n\n"+"\n".join("    "+line for line in addressing.criterion_table(
                        "\n".join(line[4:] for line in m[2].splitlines())).splitlines())+"\n", report)
    return "\n".join(map(translate, report.split("\n")))


def manual(groups):
    return "\n".join("##### " + title + "\n" + "\n".join(f"- `!glad {command}` · {effect}" for command, effect in rows)
                     for title, rows in groups)


def point_question(item):
    return {"specification":"nicht prüfbar · Spezifikation fehlt",
            "written project rules":"nicht prüfbar · schriftliche Projektregeln fehlen"}.get(
                item.get("missing_source"), {"Is this finding right, and does it still hold?": "Trifft dieser Befund noch zu?"}.get(
                    item.get("question"), addressing.safe(item.get("question") or "")))


def tally_posts(data):
    days = data["days"]
    period = "alle Zeiträume" if days is None else ("letzte 24 Stunden" if days == 1 else f"letzte {days} Tage")
    title = f"**Beiträge je Profil · {period}**"
    if not data["rows"]:
        yield title + "\n\nKeine Antworten oder Befunde vorhanden."
        return
    post = title
    for fields, labels in [
        ("findings confirmed fixed rejected deferred open alone no_location not_checkable",
         "Befunde|Bestätigt|Behoben|Abgelehnt|Vertagt|Offen|Allein|Ohne Ort|Nicht prüfbar"),
        ("turns writer reviewer pass fix question input cached output reported_usd tool_issues unanswered",
         "Antworten|Schreibschritte|Prüfschritte|Bestanden|Nachbessern|Rückfrage|Eingabe|Davon im Cache|Ausgabe|USD|Werkzeugprobleme|Ohne Antwort"),
    ]:
        fields = fields.split()
        header = f"\n\n|Profil|{labels}|\n|" + "---|" * (len(fields) + 1)
        first = True
        for row in data["rows"]:
            profile = row["profile"]
            if profile == "running session":
                if "turns" in fields:
                    continue
                profile = "Laufende Sitzung"
            cells = ["–" if row[k] is None else f"{row[k]:.4f}".replace(".", ",") if k == "reported_usd"
                     else str(row[k]) for k in fields]
            line = f"\n|`{profile}`|" + "|".join(cells) + "|"
            if len((post + (header if first else "") + line).encode()) > 3500:
                yield post
                post, first = title, True
            post += (header if first else "") + line
            first = False
    legend = ("Behoben zählt auch als bestätigt. Jeder Befund zählt beim ersten Profil mit dem jüngsten sichtbaren Urteil. "
           "Allein bedeutet bestätigt in einem Raum mit mindestens zwei Teilnehmern, ohne Befund eines anderen Profils "
           "in derselben Datei auf gleichen oder benachbarten Zeilen. Ohne Ort zählt alle Befunde ohne Ortsangabe. "
           "Verdeckte Punkte bleiben verborgen. Gelöschte Räume fehlen in der Auswertung.\n\n"
           "Antworten zählen im Raum. Die drei Prüfurteile gelten für Aufträge. Werkzeugprobleme zählen je Aufruf. "
           "Der Verbrauch enthält auch unterbrochene Aufrufe sowie ersetzte und gestoppte Räume. "
           "Die Eingabe enthält auch zwischengespeicherte Token. Nur gemeldete Werte zählen. Ein Strich steht für fehlende Angaben. "
           "In fortgesetzten Sitzungen zählt jeder Aufruf einmal. "
           "Für den Zeitraum gilt der ursprüngliche Aufruf, bei Auftragsschritten der Auftragsbeginn.")
    if len((post + "\n\n" + legend).encode()) > 3500:
        yield post
        post = title
    yield post + "\n\n" + legend


def now():
    return int(time.time()*1000)


def since(seconds):
    for unit, size in (("Tagen", 86400), ("h", 3600)):
        if seconds >= 2 * size:
            return f"vor {seconds // size} {unit}"
    return f"vor {seconds // 60} min"


ORDER = {"draft": "Entwurf", "held": "angehalten", "paused": "pausiert",
         "uncertain": "Ausgang unklar", "complete": "fertig, wartet auf Abnahme"}


ADDITION = {"waiting": "wartet auf Bestätigung", "taken in": "aufgenommen", "too late": "zu spät"}


def additions(jobs, selected=None):
    lines = []
    for job in jobs:
        for entry in job.get("additions", []):
            if selected is not None and entry["seq"] not in selected:
                continue
            line = f"{addressing.name(job)} · Ergänzung {entry['seq']} · {ADDITION[entry['state']]}"
            if entry["state"] == "too late":
                if entry.get("text"):
                    line += " · " + addressing.safe(entry["text"])[:120]
                line += " · Nach der Runde als Frage mit `!glad next Text` senden."
            lines.append(line)
    return "\n".join(lines)


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


class PreparationFailed(Blocked):
    """The engine declined this request before any room or turn was saved."""

    def describe(self):
        info = self.args[0]
        def local(key):
            return re.sub(r"[^a-zA-Z0-9._:/ +~-]", "_", str(info[key]))[:250]
        hint = {
            "space": "Speicherplatz oder Kontingent reicht nicht. Platz schaffen oder Quote prüfen.",
            "access": "Arbeitsordner prüfen. Erstellen, Schreiben, Umbenennen und Löschen müssen möglich sein.",
            "unknown": "Platzbedarf unbekannt. Datenträger und lokale Git-Objekte prüfen.",
            "lfs": "Git-LFS-Inhalte fehlen. Eine eigenständige Revision wählen.",
            "git": "Git auf dem Arbeitsrechner aktualisieren. --no-lazy-fetch fehlt.",
            "submodules": "Submodule fehlen. Eine eigenständige Revision wählen.",
        }.get(info["kind"], "Kopie fehlgeschlagen. Quelle, Revision und Berechtigungen prüfen.")
        label = f"**{local('host')}** · " + hint
        if info.get("copy"):
            label += f" Kopie {info['copy']} von {info['copies']}."
        if info.get("estimate") is not None and info.get("available") is not None:
            mib = 1024**2
            label += (f" Vorab {info['available']//mib} MiB frei, "
                      f"ca. {(info['estimate']+mib-1)//mib} MiB für {info['copies']} Kopien benötigt.")
        return label + f"\nArbeitsordner `{local('directory')}` · Kein Modell gestartet."


def build():
    """Release and source state of the Gladsheim binary this bridge calls."""
    try:
        return subprocess.run([os.environ.get("GLADSHEIM_BIN", "gladsheim"), "--version"], stdin=subprocess.DEVNULL,
                              capture_output=True, text=True, timeout=10).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""


def engine(*args, timeout=40, files=None):
    env = dict(os.environ)
    env.pop("CREDENTIALS_DIRECTORY", None)
    if args[0] in ("adr", "export", "reading-copy"):
        args = ("--channel-report", *args)
    process = subprocess.run([os.environ.get("GLADSHEIM_BIN", "gladsheim"), "--json", *args], env=env,
                             stdin=None if files else subprocess.DEVNULL,
                             input=json.dumps(files, ensure_ascii=False).encode() if files else None,
                             capture_output=True, timeout=timeout)
    if process.returncode:
        try:
            error = json.loads(process.stdout)
        except (ValueError, UnicodeError):
            error = {}
        if isinstance(error, dict) and error.get("v") == 1 and isinstance(error.get("workspace_problem"), dict):
            raise PreparationFailed(error["workspace_problem"])
        error = Blocked("Check local engine and turn state")
        error.detail = process.stderr.decode(errors="replace").strip().removeprefix("Error: ")[:500]
        if "Codex needs a ChatGPT login in auth.json" in error.detail:
            error.detail = assignment.CODEX_LOGIN
        raise error
    reply = json.loads(process.stdout)
    if reply.get("v") != 1:
        raise Blocked("Unsupported engine version")
    return reply["data"]


def signature(p):
    return digest([p.get(k) for k in ("id", "channel_id", "root_id", "user_id", "message",
                                     "edit_at", "create_at", "file_ids", "type")])


def standing(view):
    return {"together":"Gleichzeitig", "d20":"W20 je Runde"}.get(
        view["next_order"], "Reihum, " + str(view.get("first") or "a").upper() + " beginnt")


# The engine names the reason (`can`), this channel words it.
REFUSED = {
    "busy": "Diese Nachricht wurde nicht eingeplant. Die aktuelle Runde läuft noch.",
    "paused": "Pausiert. Mit `!glad resume` fortsetzen.",
    "blind": "Bewertungen sind verdeckt. Mit `!glad reveal` gemeinsam aufdecken.",
    "closed": "Geschlossen. Neues Thema mit `!glad chat Frage`.",
    "expired": "Die Zeit dieses Gesprächs ist abgelaufen. Mit `!glad mehr 24h` verlängern.",
    "budget": "Zu wenige Antworten übrig. Mit `!glad mehr 20` aufstocken.",
}


class Approvals:
    """One-time approvals live in the engine: it decides deadline, single use and content."""

    def __init__(self, call):
        self.call = call

    def grant(self, scope, binding, ttl=600, replace=False):
        return self.call("approval", "grant", "--scope", scope, "--binding", binding, "--ttl", str(ttl),
                         *(["--replace"] if replace else []))["code"]

    def redeem(self, code, scope, binding):
        self.call("approval", "redeem", code, "--scope", scope, "--binding", binding)

    def check(self, code, scope, binding):
        self.call("approval", "redeem", code, "--scope", scope, "--binding", binding, "--check")

    def withdraw(self, scope):
        self.call("approval", "withdraw", "--scope", scope)


class Bridge:
    def __init__(self, channel, config, state, call=engine):
        self.channel = channel
        self.desktop_home = None
        self.last = {}
        self.addition_posts = {}
        self.work_posts = {}
        self.call = call
        self.desktop = config.get("desktop", True)
        if not isinstance(self.desktop, bool):
            raise Blocked("Expected a boolean for desktop")
        # `profiles` stays readable: it is part of the scope of rooms opened with it.
        if config.get("shared_defaults") is not True:
            raise SystemExit("The bridge has no recipients of its own. Set shared_defaults to true; "
                             "`gladsheim configure --import-room FILE` takes over a room's existing pair first.")
        self.projects = config.get("projects", {})
        self.room_projects = dict(self.projects)
        self.source_views = {}
        self.sources_checked = 0
        aliases = set()
        for name, spec in self.projects.items():
            alias = projects.github_alias(spec)
            if "github_snapshot" in spec:
                if ("github" in spec or "github_pinned" in spec or len(spec.get("revision",""))!=40
                        or type(spec.get("reserve_mib")) is not int or spec["reserve_mib"]<=0):
                    raise Blocked("Pin one public commit and specify a positive reserve_mib")
            if "github_pinned" in spec or "github" in spec or "github_snapshot" in spec:
                if (("github_pinned" in spec and "github" in spec)
                        or not isinstance(alias, str) or not projects.SLUG.fullmatch(alias)
                        or alias.casefold() in aliases or alias.split("/")[1] in (".", "..")):
                    raise Blocked("Choose one unique GitHub mapping per project")
                aliases.add(alias.casefold())
            if (not re.fullmatch(r"[a-zA-Z0-9_.-]+", name)
                    or not Path(spec["path"]).is_absolute()
                    or not re.fullmatch(r"[a-f0-9]{40}(?:[a-f0-9]{24})?", spec["revision"])):
                raise Blocked("Pin each allowed project by absolute path and full commit")
        self.conversation = config.get("conversation", False)
        if not isinstance(self.conversation, bool):
            raise Blocked("Expected a boolean for conversation")
        self.state_file = Path(state) if str(state) != ":memory:" else Path(tempfile.mkdtemp()) / "memory"
        self.approvals = Approvals(call)
        self.db = sqlite3.connect(state, isolation_level=None)
        self.db.execute("CREATE TABLE IF NOT EXISTS readers(id TEXT PRIMARY KEY)")
        channel.readers = {r[0] for r in self.db.execute("SELECT id FROM readers")}
        self.db.executescript("""
            CREATE TABLE IF NOT EXISTS work_threads(room TEXT PRIMARY KEY,root TEXT,ticket TEXT);
            CREATE TABLE IF NOT EXISTS work_cards(room TEXT PRIMARY KEY,root TEXT,msg TEXT,signature TEXT,
                card TEXT,stamp TEXT,body TEXT,created INTEGER);
            CREATE TABLE IF NOT EXISTS mobile(
                code_hash TEXT PRIMARY KEY, room TEXT, issued INTEGER, snapshot TEXT,
                root TEXT UNIQUE, stamp TEXT, closed INTEGER DEFAULT 0);
            CREATE TABLE IF NOT EXISTS desktop_posts(room TEXT PRIMARY KEY, root TEXT UNIQUE, stamp TEXT);
            CREATE TABLE IF NOT EXISTS desktop_origins(room TEXT PRIMARY KEY,root TEXT,stamp TEXT);
            CREATE TABLE IF NOT EXISTS sent_answers(room TEXT,root TEXT,job TEXT,key TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS previews(
                post TEXT PRIMARY KEY,root TEXT,code TEXT UNIQUE,stamp TEXT,created INTEGER,
                consumed INTEGER DEFAULT 0);
            CREATE TABLE IF NOT EXISTS shown_points(
                root TEXT, room TEXT, num INTEGER, version INTEGER, guard TEXT NOT NULL,
                PRIMARY KEY(root,room,num));
            CREATE TABLE IF NOT EXISTS asides(room TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS queued(room TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS preparation(root TEXT PRIMARY KEY,stamp TEXT,request TEXT);
            CREATE TABLE IF NOT EXISTS cursor(scope TEXT PRIMARY KEY,ts INTEGER);
            CREATE TABLE IF NOT EXISTS board(scope TEXT PRIMARY KEY,post TEXT,checked INTEGER);
            CREATE TABLE IF NOT EXISTS inbox(id TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS received(id TEXT PRIMARY KEY,stamp TEXT,created INTEGER,room TEXT,last_job TEXT);
            CREATE TABLE IF NOT EXISTS rooms(root TEXT PRIMARY KEY,room TEXT UNIQUE,stamp TEXT);
            CREATE TABLE IF NOT EXISTS pending(id TEXT PRIMARY KEY,root TEXT UNIQUE,
                stamp TEXT,jobs TEXT,stage TEXT);
            CREATE TABLE IF NOT EXISTS room_status(
                root TEXT PRIMARY KEY,msg TEXT,stamp TEXT,jobs TEXT,receipt TEXT,completed TEXT);
            CREATE TABLE IF NOT EXISTS outbox(id TEXT PRIMARY KEY,receipt TEXT);
            CREATE TABLE IF NOT EXISTS notices(id TEXT PRIMARY KEY,root TEXT,msg TEXT,stamp TEXT,body TEXT,tries INTEGER DEFAULT 0);
            CREATE TABLE IF NOT EXISTS conversation(singleton INTEGER PRIMARY KEY,since INTEGER);
            CREATE TABLE IF NOT EXISTS links(root TEXT PRIMARY KEY,topic TEXT,stamp TEXT);
            CREATE VIEW IF NOT EXISTS threads AS
                SELECT root,room,stamp,root AS topic FROM rooms
                UNION ALL SELECT l.root,r.room,l.stamp,l.topic FROM links l JOIN rooms r ON r.root=l.topic;
            CREATE TABLE IF NOT EXISTS proposals(root TEXT PRIMARY KEY,data TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS review_threads(root TEXT PRIMARY KEY,room TEXT UNIQUE);
            CREATE VIEW IF NOT EXISTS active_threads AS
                SELECT t.root,coalesce(r.room,t.room) AS room,t.stamp,t.topic
                FROM threads t LEFT JOIN review_threads r USING(root);
        """)
        if self.one("SELECT 1 FROM sqlite_master WHERE name='choices'"):
            # Recipients moved to the engine. Only which rooms are asides stays here.
            self.db.execute("INSERT OR IGNORE INTO asides SELECT room FROM choices WHERE json_extract(settings,'$.advice')")
        sources.setup(self.db)
        successor.setup(self.db)
        # Intake can change without losing the pinned channel, profiles or rooms.
        scope = digest({k: v for k, v in config.items() if k not in ("handover","conversation", "projects", "shared_defaults", "desktop")})
        self.db.execute("INSERT INTO cursor SELECT ?,? WHERE NOT EXISTS(SELECT 1 FROM cursor)",
                        (scope, now()))
        self.scope = scope
        if self.one("SELECT scope FROM cursor") != scope:
            raise Blocked("Keep a separate database per origin, profile pair and audience")

        if self.conversation:
            self.db.execute("INSERT OR IGNORE INTO conversation VALUES(1,?)", (now(),))
        else:
            self.db.execute("DELETE FROM conversation")
        self.since = self.one("SELECT since FROM conversation")
        # Single user: one owner works here, others only read the channel.
        if "handover" in config:
            raise SystemExit("handover was removed: Gladsheim is single-user. Delete the key from the bridge config.")
        self.channel.desktop_origin = self.desktop_origin
        if self.desktop:
            self.link_desktop()

    def desktop_origin(self, post):
        return (post.get("user_id")==self.channel.bot and post.get("channel_id")==self.channel.channel
                and not post.get("root_id") and not post.get("delete_at") and not post.get("edit_at")
                and self.one("SELECT stamp FROM desktop_posts WHERE root=?",post["id"])==signature(post))

    def export_desktop(self):
        if not self.desktop_home:
            return
        for path in sorted(self.desktop_home.glob("share-*.request"))[:8]:
            match=re.fullmatch(r"share-([0-9a-f-]{36})\.request",path.name)
            if not match:
                continue
            room=match[1]
            status="changed"
            root=stamp=None
            try:
                request=json.loads(path.read_text())
                if (not isinstance(request,dict) or not self.desktop or not self.conversation or request.get("scope")!=self.scope
                        or not 0 < request["expires"]-time.time() <= 60):
                    continue
                self.channel.check()
                if not self.current_catalog():
                    continue
                data=self.call("chat-preview",room)
                if (getattr(self.channel,"name",self.channel.channel)!=self.desktop_name
                        or data["room"]!=room or data["scope"]!=self.scope or data["channel"]!=self.channel.channel
                        or data["destination"]!=self.destination or data["digest"]!=request.get("digest")
                        or request["expires"]<=time.time()):
                    continue
                project=data["project"]
                if project and self.projects.get(project["name"],{}).get("revision")!=project["revision"]:
                    continue
                # One attempt per room even across a crash or a lost create receipt.
                status="uncertain"
                if not self.db.execute("INSERT OR IGNORE INTO desktop_posts(room) VALUES(?)",(room,)).rowcount:
                    continue
                receipt="desktop-root-"+room
                root=self.channel.start_thread(data["header"],receipt)
                post=self.channel.get(root)
                if (post.get("user_id")!=self.channel.bot or post.get("channel_id")!=self.channel.channel
                        or post.get("message")!=data["header"] or post.get("root_id") or post.get("edit_at")
                        or post.get("props",{}).get("gladsheim_receipt")!=receipt):
                    continue
                stamp=signature(post)
                self.db.execute("UPDATE desktop_posts SET root=?,stamp=? WHERE room=?",(root,stamp,room))
                for item in data["messages"]:
                    job,text=item["job"],item["text"].rstrip()
                    for key, part in self.parts(f"desktop-history-{job}", text):
                        self.checked(root,root,stamp)
                        self.publish_answer(root,room,job,key,part)
                self.checked(root,root,stamp)
                if not self.current_catalog() or self.call("chat-preview",room,"--bind-digest",data["digest"])["digest"]!=data["digest"]:
                    continue
                self.bind(root,room,stamp,False)
                if data.get("assignment"):
                    self.db.execute("INSERT OR REPLACE INTO work_threads VALUES(?,?,?)",(room,root,data["assignment"]))
                self.link_desktop()
                status="linked"
            except (Blocked,OSError,ValueError,TypeError,KeyError,subprocess.SubprocessError):
                pass
            finally:
                if status=="uncertain" and root and stamp:
                    try:
                        self.checked(root,root,stamp)
                        self.channel.reply(root,"Übertragung unbestätigt. Bitte den Verlauf hier und im Terminal prüfen. Kein automatischer Neuversand.","desktop-uncertain-"+room)
                    except (Blocked,OSError,ValueError,TypeError,KeyError,subprocess.SubprocessError):
                        pass
                with tempfile.NamedTemporaryFile(mode="w",dir=path.parent,delete=False) as out:
                    out.write(status)
                os.replace(out.name,path.with_suffix(".status"))
                path.unlink(missing_ok=True)

    def offer(self, room, include_reply=False):
        """One channel, one use. Never turn a private conversation into a writable thread."""
        progress = self.call("progress", room)
        preview, pin = self.mobile_text(room) if include_reply else ("", None)
        code = secrets.token_hex(8)
        self.db.execute("DELETE FROM mobile WHERE root IS NULL AND issued<?", (now()-600000,))
        self.db.execute("INSERT INTO mobile(code_hash,room,issued,snapshot) VALUES(?,?,?,?)",
                        (digest(code), room, now(), pin))
        return code, self.checkpoint(progress), preview

    def mobile_text(self, room):
        view = self.call("show", room)
        job = next((j for j in reversed(view["jobs"]) if j.get("answer") and not j.get("omission")), None)
        if not job or view["phase"] not in ("open","decided","superseded"):
            raise Blocked("No published reply")
        text = addressing.safe(job["seat"].upper()+" · "+job["answer"])
        text += addressing.details(job)
        return text, digest([view["revision"], job["job"], text])

    @staticmethod
    def checkpoint(info):
        # This is the engine's receipt. A chat receipt only confirms publication.
        if info.get("testing"):
            return f"Stand {info['checkpoint']} · Projekttest läuft · {info['remaining']} Antworten übrig"
        deadline = time.strftime("%d.%m.%Y %H:%M %Z",time.localtime(info["deadline"]))
        step = {"Test did not finish": "Projekttest nicht abgeschlossen",
                "project test finished": "Projekttest beendet"}.get(info["step"], info["step"])
        return (f"Stand {info['checkpoint']} · {step} · {info['phase']}"
                + (" · pausiert" if info["paused"] else "")
                + f"\n{info['remaining']} Antworten übrig · bis {deadline}"
                + f"\nRevision {info['revision']}")

    def mobile(self, p, root, op, question, say):
        msg = p["id"]
        stamp = signature(p)
        if msg == root and op == "watch":
            self.db.execute(
                "UPDATE mobile SET root=?,stamp=? WHERE code_hash=? AND root IS NULL "
                "AND issued BETWEEN ? AND ? AND closed=0",
                (root,stamp,digest(question),now()-600000,min(now(),p["create_at"]+30000)))
        row = self.db.execute(
            "SELECT room,issued,snapshot,stamp,closed FROM mobile WHERE root=?", (root,)
        ).fetchone()
        if not row:
            if op != "watch":
                return False
            say("Kein gültiger Lesecode. Im Terminal eine neue Vorschau erstellen.")
            return True
        room, issued, snapshot, original, closed = row
        if original != signature(self.channel.get(root)):
            raise Blocked("Changed watch request")
        if closed or not 0 <= now()-issued < 86400000:
            say("Diese Leseansicht ist geschlossen.")
            return True
        if op == "unwatch" and not question:
            self.db.execute("UPDATE mobile SET closed=1 WHERE root=?", (root,))
            say("Leseansicht geschlossen. Bereits geteilte Kopien bleiben im Thread.")
            return True
        if op == "read" and snapshot and not question:
            try:
                reply, current = self.mobile_text(room)
            except Blocked:
                reply, current = "", None
            if reply and current == snapshot:
                for key, part in self.parts(f"watch-{msg}", reply, limit=3000):
                    self.checked(root,msg,stamp)
                    if original != signature(self.channel.get(root)):
                        raise Blocked("Changed watch request")
                    self.send(root, key, part)
                return True
        summary = self.checkpoint(self.call("progress",room))
        self.checked(root,msg,stamp)
        if original != signature(self.channel.get(root)):
            raise Blocked("Changed watch request")
        detail = "Nur Lesen. Mit !glad status aktualisieren oder !glad unwatch schließen."
        if snapshot:
            detail += " !glad read zeigt die freigegebene Antwort."
        if op == "read":
            detail = "Keine aktuelle Freigabe. Die Antwort bitte im Terminal erneut prüfen."
        elif op not in ("status","watch"):
            detail = "Keine Aktion ausgeführt. "+detail
        say(summary+"\n"+detail)
        return True

    def current_catalog(self):
        data=json.loads((self.desktop_home/"mattermost.json").read_text())
        return (isinstance(data,dict) and data.get("scope")==self.scope
                and data.get("projects")==catalog_pins(self.projects))

    def link_desktop(self):
        # Reconnect only rooms with an acknowledged engine origin.
        rows = self.db.execute("""
            SELECT room,root,stamp FROM active_threads
            WHERE room NOT IN (SELECT room FROM desktop_origins)
              AND (root=topic OR room IN (SELECT room FROM review_threads))
            UNION SELECT room,root,stamp FROM rooms
            WHERE room NOT IN (SELECT room FROM desktop_origins)
        """).fetchall()
        for room, root, stamp in rows:
            try:
                if self.call("show", room).get("mattermost") != self.scope:
                    print("Missing room binding. Open the original conversation before sharing.",file=sys.stderr)
                    continue
                self.call("bind-chat", room, self.scope)
            except Blocked as error:
                if "room was deleted" in getattr(error, "detail", ""):
                    continue
                raise
            self.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)", (room,root,stamp))

    def call_owner(self, text):
        return f"@{self.channel.api('/users/'+self.channel.owner)['username']} {text}"

    def publish_assignment(self, item):
        key=item["notice"]
        root=None
        if "assignment" in item:
            room,ticket=item["room"],item["assignment"]["ticket"]
            root=self.one("SELECT root FROM work_threads WHERE room=? AND ticket=?",room,ticket)
            if root:
                stamp=self.one("SELECT stamp FROM active_threads WHERE root=? AND room=?",root,room)
            else:
                # An assignment started at the terminal has no thread of its own.
                origin=self.db.execute("SELECT root,stamp FROM desktop_origins WHERE room=?",(room,)).fetchone()
                root,stamp=origin or (None,None)
            try:
                if not stamp or self.one("SELECT room FROM active_threads WHERE root=?",root)!=room:
                    raise Blocked("Thread changed")
                self.checked(root,root,stamp)
            except Blocked:
                self.call("chat-receipt",self.scope,key,"held")
                return
        text=self.call_owner(assignment.notice(item))
        # Claim this occasion before either post. A lost reply must never repeat it.
        self.call("chat-receipt",self.scope,key,"uncertain")
        if root:
            self.db.execute("INSERT OR REPLACE INTO work_threads VALUES(?,?,?)",(room,root,ticket))
            self.send(root,key,text)
        else:
            post=self.channel.start_thread(text,key)
            # Remember it, so a reply gets an answer instead of silence.
            self.db.execute("INSERT OR IGNORE INTO desktop_posts VALUES(?,?,?)",
                            (key,post,signature(self.channel.get(post))))
        self.call("chat-receipt",self.scope,key,"sent")

    def publish_desktop(self):
        if not self.desktop_home and not self.one("SELECT 1 FROM desktop_origins LIMIT 1"):
            return
        for item in self.call("chat-queue", self.scope):
            if "notice" in item:
                self.publish_assignment(item)
                continue
            if not self.desktop:
                continue
            room, job = item["room"], item["job"]
            origin = self.db.execute("SELECT root,stamp FROM desktop_origins WHERE room=?", (room,)).fetchone()
            if not origin:
                continue
            root, stamp = origin
            view = self.call("show",room)
            entry = next(j for j in view["jobs"] if j["job"] == job)
            status = "held"
            if (view.get("mattermost") == self.scope and entry.get("delivery_status") == "queued"
                    and view["phase"] in ("open","decided","superseded")
                    and entry.get("answer") and not entry.get("omission")):
                try:
                    self.checked(root,root,stamp)
                    if self.one("SELECT room FROM active_threads WHERE root=?",root) != room:
                        raise Blocked("Thread changed")
                    seat = addressing.name(entry)
                    question = entry.get("display_question") or entry["question"].split("\n\nPublished contribution by ",1)[0]
                    index = view["jobs"].index(entry)+1
                    answer = steps.published(self, room, entry) or entry["answer"]
                    report = entry.get("asked_by") == entry["seat"]
                    material = self.turn_material(self.launched(view), entry)
                    text = (f"**{seat} meldet**{material}\n{answer}" if report else
                            f"**Am Rechner** · Antwort {index} · {question}\n\n**{seat}**{material}\n{answer}")
                    text += addressing.details(entry)
                    if entry.get("additions"):
                        text += "\n" + additions([entry])
                    if entry.get("tool_issue"):
                        text = TOOL_WARNING + "\n" + text
                    if entry.get("limits"):
                        text = addressing.limit_text(entry["limits"]) + "\n" + text
                    text = text.replace("@","@\u200b").replace("![","! [")
                    if report:
                        # Nobody waits for a report, so it calls the owner. Only this name is live.
                        text = self.call_owner(text)
                    for key, part in self.parts(f"desktop-{job}", text):
                        self.checked(root,root,stamp)
                        status = "uncertain"
                        self.publish_answer(root,room,job,key,part)
                    status = "sent"
                except Blocked:
                    # Missing originals and ambiguous receipts are never reposted.
                    pass
            self.call("chat-receipt",self.scope,job,status)

    def one(self, sql, *args):
        row = self.db.execute(sql, args).fetchone()
        return row[0] if row else None

    def defaults(self, project=None, *, seats="ab"):
        """Recipients and limits a new conversation starts with. The engine refuses incomplete ones."""
        return self.call("defaults", "--seats", seats,
                         *(["--source", json.dumps(project, sort_keys=True)] if project else ["--global"]))

    @staticmethod
    def launched(view):
        """What the engine opened this room with."""
        launch = view["launch"]
        source = launch.get("source") or "Raum"
        choice = dict(launch, source={"successor":"Weiterberatung"}.get(source,source),
                      pair=[p or "Sitzung" for p in launch["pair"]])
        project = launch.get("project") or {}
        choice["revision"] = (view.get("material") or {}).get("project_revision", project.get("revision"))
        # A recheck has its own turn. A later recheck moves its input into the point's history.
        inputs = {}
        for point in view.get("points", []):
            if point.get("material") and point.get("check_job"):
                inputs[point["check_job"]] = point["input_revision"] if point["material"] == "original" else None
            for old in point.get("past", []):
                if old.get("check_job"):
                    inputs[old["check_job"]] = old["basis"]["commit"]
        choice["inputs"] = inputs
        return choice

    @staticmethod
    def turn_material(choice, job):
        kind = (job.get("voice") or {}).get("kind")
        if job.get("point_questions"):
            return " · nur die ausgewählten Aussagen, keine Git-Kopie"
        if kind == "moderation":
            return " · gemeinsamer Verlauf, keine Git-Kopie"
        if kind == "step":
            return " · gemeinsamer Verlauf und freigegebene Quellen, keine Git-Kopie"
        revision = choice["revision"]
        point = job.get("point") or {}
        if point.get("material"):
            revision = point["input_revision"] if point["material"] == "original" else None
        elif job["job"] in choice["inputs"]:
            revision = choice["inputs"][job["job"]]
        elif job.get("reassessment"):
            return " · Grundlage unbekannt"
        elif not revision:
            return ""
        if not revision:
            return " · nur die Aussage, keine Git-Kopie"
        name = (choice.get("project") or {}).get("name")
        return " · Git · " + (name + " · " if name else "") + revision[:12]

    @staticmethod
    def describe(choice):
        roster=" · ".join(f"{icon} {seat.upper()} {profile}" for icon,seat,profile in
                          zip("👀🧠🔵🟢🟡🟠🟣⚪",addressing.SEATS,choice["pair"]))
        return (f"{roster} · {choice['source']}"
                + (f" · {choice['turns']} Antworten · {choice['hours']} Stunden" if choice.get("turns") else ""))

    def context(self, room, *, detailed):
        """Describe only the material currently supplied to the participants."""
        view = self.call("show", room) if room else {}
        material = view.get("material")
        if room and not material:
            return "Kontext unbekannt. Bitte die lokale Engine aktualisieren.", True
        revision = (material or {}).get("project_revision")
        name = ((view.get("launch") or {}).get("project") or {}).get("name")
        label = f"{name} · " if name else ""
        if not detailed:
            return (f"Aktuell ausgecheckt · {label}{revision}" if revision else "Aktuell ist kein Repo eingebunden."), bool(revision)
        choice = self.launched(view) if room else self.defaults()
        purpose = (material or {}).get("purpose", "chat")
        title = {"topic":"Textprüfung", "chat":"Gespräch", "brainstorm":"Brainstorming",
                 "review":"Git-Review"}.get(purpose, "Gespräch")
        opening = (material or {}).get("opening")
        if revision and opening == "ordered":
            title = "Git-Gespräch"
        lines = ["**"+title+" · "+("aktuell" if room else "Vorschau")+"**"]
        for seat, profile in zip(addressing.SEATS,choice["pair"]):
            role = view.get("setup",{}).get(seat) or ("Reviewer" if purpose in ("review","topic") else "Teilnehmer")
            role = re.sub(r"[^\w .-]", "_", role)
            lines.append(f"{seat.upper()} · {profile} · {role}")
        if revision:
            lines.append(f"Je eine Git-Kopie mit Historie · {label}{revision}")
        else:
            lines.append("Nur Gesprächstext und freigegebene Quellen. Kein Projekt ausgecheckt.")
        count = (material or {}).get("shared_sources",0)
        lines.append(f"Zusätzliche gemeinsame Quellen: {count}. Leseauftrag für die Gruppe. "
                     "Weitere Zugriffe der Clients sind unbekannt.")
        if revision and opening == "ordered":
            lines.append("Offene Runde. Die zweite Antwort berücksichtigt die erste. Kein Aufdecken nötig.")
        elif revision and opening == "independent" and view.get("phase") == "open":
            lines.append("Die Ersturteile wurden unabhängig erstellt und danach aufgedeckt.")
        elif purpose in ("review","topic") and view.get("phase") == "blind":
            lines.append("Alle Beteiligten sehen dieselben Quellen. Gladsheim hält Entwürfe bis zur Freigabe zurück. Betriebssystemzugriffe sind ungeprüft.")
        return "\n".join(lines), bool(revision)

    def guide(self, root, channel, *, current=True):
        """What fits this conversation now. Everything else is in MANUAL."""
        topic = projects.current_topic(self) if channel and self.conversation else root
        room = self.one("SELECT room FROM active_threads WHERE root=?",topic)
        title, here = "**Gladsheim**", []
        if current and room:
            try:
                view = self.call("show",room)
            except (Blocked, OSError, subprocess.SubprocessError):
                view = {}
            revision = (view.get("material") or {}).get("project_revision")
            phase = view.get("phase")
            if view.get("material"):
                title += " · Aktuell · " + ("Git " + revision[:12] if revision else "Text ohne Checkout")
            else:
                title += " · Stand derzeit unbekannt"
            if view.get("paused") and phase in ("blind","open"):
                title += " · pausiert"
                here = [("resume","fortsetzen"), ("stop","beenden")]
            elif phase == "blind":
                title += " · unabhängige Antworten"
                here = [("reveal","gemeinsam aufdecken"), ("add Text","laufende Antworten ergänzen")]
                if view.get("can", {}).get("partial"):
                    here.append(("reveal teil","fehlende Antworten nach Bestätigung auslassen"))
            elif phase == "open":
                here = [("next Frage","alle fragen" + (". Oder einfach weiterschreiben" if self.conversation else "")),
                        ("a Frage","nur A fragen"), ("w20 Frage","Reihenfolge auswürfeln"),
                        ("add Text","laufende Antworten ergänzen"), ("forseti A","Stand zusammenfassen"),
                        ("decide Beschluss | Beleg","abschließen")]
            elif phase == "decided":
                title += " · beschlossen"
                here = [("weiter Frage","Folgegespräch zu diesem Beschluss vorschauen"),
                        ("revisit 15.01.2027","Wiedervorlage ändern oder mit !glad revisit ohne löschen"),
                        ("export lesbar","Lesefassung veröffentlichen")]
                if revision:
                    here = [("work Codex implementiert, Claude prüft","Umsetzung entwerfen"),
                            ("work accept","fertige Arbeit ansehen und abnehmen"), *here]
            if not here:
                here = [("status","Stand prüfen")]
        fresh_start = [("chat Frage","neues Gespräch, auch mit bis zu vier Textdateien"),
                       ("issue URL Frage","öffentliches GitHub-Issue oder Pull Request mitgeben")]
        if self.projects:
            fresh_start += [("repos","über Code sprechen"), ("source NAME Frage","Projekt unabhängig prüfen")]
        body = title + "\n" + manual(([("Hier weiter", here)] if here else []) + [("Neu beginnen", fresh_start)])
        if not self.projects:
            body += "\nKein Git-Projekt freigegeben."
        return body + "\n\nAlle Befehle mit `!glad help all`."

    def parts(self, prefix, text, *, head="", limit=3500, block=None, first=""):
        """Use source offsets. Only old attempts keep the old cuts for exact receipt recovery."""
        opening = "```" + block + "\n" if block is not None else ""
        closing = "\n```" if opening else ""
        start = 0
        parts = []
        while start < len(text) and self.one("SELECT 1 FROM outbox WHERE id=?", f"{prefix}-{start}"):
            body = head + (first if not start else "") + opening + text[start:start+limit] + closing
            yield f"{prefix}-{start}", body
            start += limit
        if start >= len(text):
            return
        if not start and len(head + first + opening + text + closing) <= limit:
            yield prefix+"-0", head + first + opening + text + closing
            return

        # Track fences in the original text so a hard cut never creates a new delimiter.
        room = limit - len(head) - len(f"Teil {len(text)} von {len(text)}\n\n")
        fences = [(0, opening, closing)]
        fence = ""
        for m in re.finditer(r"(?m)^( {0,3})(`{3,}|~{3,})([^\n]*)", text if block is None else ""):
            spaces, token, info = m.groups()
            if not fence and len(m[0]) + len(token) + 8 < room:
                fence = token
                fences.append((m.end(), m[0]+"\n", "\n"+spaces+token))
            elif fence and token.startswith(fence) and not info.strip():
                fence = ""
                fences.append((m.end(), "", ""))
        reserve = max(len(close) for _, _, close in fences)
        index = 0
        while index+1 < len(fences) and fences[index+1][0] <= start:
            index += 1
        previous = start // limit
        while start < len(text):
            before = fences[index][1]
            if start and text[start-1] != "\n" and not before:
                line = text.rfind("\n", 0, start)+1
                if text.startswith("    ", line):
                    before = "    "
            if not start:
                before = first + before
            end = min(len(text), start + room - len(before) - reserve)
            if end <= start:
                raise Blocked("Post header too long")
            if end < len(text):
                for sep in ("\n\n", "\n", " "):
                    at = text.rfind(sep, start, end)
                    if sep == "\n" and index+1 < len(fences) and fences[index+1][0] == at:
                        # Keep a lone opening fence with the first line of code.
                        if text[start:at]+"\n" == fences[index+1][1]:
                            continue
                    if at > start and text[start:at].strip():
                        end = at + len(sep)
                        break
            while index+1 < len(fences) and fences[index+1][0] <= end:
                index += 1
            parts.append((start, before + text[start:end] + fences[index][2]))
            start = end
        for n, (offset, body) in enumerate(parts, previous+1):
            yield f"parts-{prefix}-{offset}", head + f"Teil {n} von {previous+len(parts)}\n\n" + body

    def send(self, root, key, text):
        # Record intent before network I/O. Only recover an exact match.
        if self.db.execute("INSERT OR IGNORE INTO outbox VALUES(?,NULL)", (key,)).rowcount:
            receipt = self.channel.reply(root, text, key)
        else:
            receipt = self.one("SELECT receipt FROM outbox WHERE id=?", key)
            if receipt:
                return receipt
            receipt = self.channel.recover(root, key, text)
        self.db.execute("UPDATE outbox SET receipt=? WHERE id=?", (receipt, key))
        return receipt

    def publish_answer(self,root,room,job,key,body):
        self.db.execute("INSERT OR IGNORE INTO sent_answers VALUES(?,?,?,?)",(room,root,job,key))
        self.send(root,key,body)

    def publication_status(self,root,room,view):
        rows=self.db.execute("SELECT s.job,o.receipt FROM sent_answers s LEFT JOIN outbox o ON o.id=s.key "
                             "WHERE s.root=? AND s.room=?",(root,room)).fetchall()
        if not rows:
            return ""
        positions={j["job"]:str(i) for i,j in enumerate(view["jobs"],1)}
        try:
            available=self.channel.published(root)
        except (Blocked,OSError,ValueError):
            return "\nChatverlauf nicht prüfbar. Keine automatische Wiederholung."
        missing={positions.get(job,"?") for job,id in rows if id and id not in available}
        lines=[]
        if missing:
            lines.append("Im Chat fehlt Antwort "+", ".join(sorted(missing))+". Lokal nachsehen. Keine erneute Veröffentlichung.")
        if any(not receipt for _,receipt in rows):
            lines.append("Zustellung unklar. Kein erneuter Versand auf Verdacht.")
        return "".join("\n"+line for line in lines)

    def correction(self,room,root,view):
        """The engine keeps the draft and refuses it after a newer answer;
        the bridge only checks that the Mattermost post it came from is unchanged."""
        draft=self.call("correction","show",room)
        if not draft:
            return None
        msg,_,stamp=draft["origin"].partition(":")
        self.checked(root,msg,stamp)
        return draft["text"]

    def checked(self, root, post_id, stamp, readers=None):
        self.channel.check(readers)
        post = self.channel.get(post_id)
        if (signature(post) != stamp or post.get("props", {}).get("from_webhook")
                or (post["user_id"] != self.channel.owner
                and not (post_id==root and self.desktop_origin(post)))
                or (post.get("root_id") or post_id) != root):
            raise InvalidPost("Changed source")
        first = self.channel.get(root) if root != post_id else post
        original = self.one("SELECT stamp FROM active_threads WHERE root=?", root)
        topic = self.one("SELECT topic FROM links WHERE root=?", root)
        if topic and signature(self.channel.get(topic)) != self.one("SELECT stamp FROM rooms WHERE root=?", topic):
            raise InvalidPost("Changed topic")
        if ((first["user_id"] != self.channel.owner and not self.desktop_origin(first)) or first.get("root_id")
                or (original and original != signature(first))):
            raise InvalidPost("Changed thread")

    @staticmethod
    def seated(choice, view):
        # A seat held by a running session shows as such; its stand-in profile runs nothing.
        # "Sitzung getrennt": nobody waits for that seat's turn right now.
        held = {p["seat"]: "Sitzung" if p.get("listening") else "Sitzung getrennt"
                for p in view.get("participants", []) if p.get("session")}
        return dict(choice, pair=[held.get(s, p) for s, p in zip(addressing.SEATS, choice["pair"])])

    def activity(self, choice, jobs, stage, paused=False, end=None, *, live=False):
        active = set()
        lines = []
        for j in jobs:
            seat = j["seat"]
            if j.get("voice"):
                profile, icon = j["voice"]["profile"], "🔎"
            else:
                profile = choice["pair"][addressing.SEATS.index(seat)]
                icon = "👀🧠🔵🟢🟡🟠🟣⚪"[addressing.SEATS.index(seat)]
            state = j["state"]
            partial = None
            if state == "done" and not j.get("omission"):
                label = "✓ fertig"
            elif end:
                label = end
            elif j.get("native", {}).get("state") == "started":
                active.add(seat)
                label = "arbeitet …"
                step = j.get("progress")
                if step:
                    if live and stage != "blind" and step.get("last"):
                        partial = step.get("partial")
                    label += " · " + addressing.step_text(step, stage == "blind")
            elif paused:
                label = "pausiert"
            elif state == "waiting":
                label = "wartet auf " + next((x["seat"].upper() for x in jobs if x["state"]!="done"), "Start")
            else:
                label = {"Sitzung": "wartet auf die Sitzung",
                         "Sitzung getrennt": "nicht verbunden, antwortet nach dem Wiederverbinden",
                         }.get(profile, "startet …")
            profile = profile.split()[0] if profile.startswith("Sitzung") else profile
            role = " · "+addressing.safe(j["role"]) if j.get("role") else ""
            material = self.turn_material(choice, j)
            lines.append(f"{icon} **{addressing.name(j)}**{role} · `{profile}`{material} · {label}")
            if partial:
                tail = addressing.safe(partial[-600:]).replace("`", "'")
                tail = tail.replace("://", ":\u200b//").replace("](", "]\u200b(")
                lines.append(f"{addressing.name(j)} schreibt gerade, noch nicht fertig")
                lines.extend("> ` " + line + " `" for line in tail.splitlines())
                lines.append("")
            if j.get("additions"):
                lines.append(additions([j]))
            if j.get("limits"):
                lines.append(addressing.limit_text(j["limits"]))
        title = "Unabhängige Bewertungen" if stage == "blind" else " → ".join(
            addressing.name(j) for j in jobs)
        if not end and any(j["state"] != "done" for j in jobs):
            title += " · pausiert" if paused else " · `!glad stop`"
        summary=jobs[0].get("discussion",{}).get("summary") if jobs else None
        if summary:
            order=summary.split("   ·   ",1)[0].replace("Round robin","Reihum").replace("D20","W20")
            title=order+" · "+title
        if not end and any(j["state"]!="done" for j in jobs):
            lines.append("Zusatz mit `!glad add Text` oder nur für B mit `!glad add B Text`. "
                         "Korrektur als Entwurf mit `!glad correct Text`.")
            if stage!="blind" and not paused:
                lines.append("Nur diese Runde abbrechen mit `!glad interrupt`. Verbrauchte Antworten bleiben gezählt.")
        title += " · " + choice["source"]
        return "**"+title+"**\n"+"\n".join(lines), active

    def update(self, msg, root, stamp, body, active, *, live=False):
        receipt = self.one("SELECT receipt FROM outbox WHERE id=?", "notice-"+msg)
        if not receipt:
            return False
        fingerprint = digest(body)
        previous, after = self.last.get(msg, (None, 0))
        if previous == fingerprint or live and time.monotonic() < after:
            return True
        try:
            self.checked(root, msg, stamp)
            if self.channel.progress(root, msg, receipt, body, active, live=live) is False:
                return False
            self.last[msg] = fingerprint, time.monotonic() + 3 if live else 0
            return True
        except (Blocked, OSError, ValueError):
            print("Progress unavailable. Check channel and service permissions.", file=sys.stderr)
            return False

    def handled(self, msg):
        # All inbox IDs from older bridges count as handled too.
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            self.db.execute("DELETE FROM received WHERE id=?", (msg,))
            return self.db.execute("INSERT OR IGNORE INTO inbox VALUES(?)", (msg,)).rowcount

    def incoming(self, p, *, deferred=False):
        text = p.get("message", "").strip()
        attached = bool(p.get("file_ids"))
        if (p.get("user_id") != self.channel.owner or p.get("channel_id") != self.channel.channel
                or p.get("type") or p.get("edit_at") or p.get("delete_at")
                or p.get("props", {}).get("from_webhook") or (not text and not attached)):
            return
        plain = text.split()[:1] != ["!glad"]
        if plain and (not self.conversation or p["create_at"] <= self.since
                      or text.startswith(("!glad", "/"))):
            return
        msg = identifier(p["id"])
        root = identifier(p.get("root_id") or msg)
        if self.one("SELECT 1 FROM desktop_posts WHERE root=? AND room LIKE 'work-%'", root):
            # The notice belongs to no room, so nothing here can start or accept anything.
            if self.handled(msg):
                self.send(root, "notice-"+msg, assignment.LOCAL)
            return
        words = text.split(None, 2)
        op = words[1].lower() if len(words) >= 2 else "help"
        question = words[2].strip() if len(words) > 2 else ""
        if op == "w20":
            op = "d20"
        if op == "extend":
            op = "mehr"
        follow_ups = ("next", "d20", "mention", *addressing.SEATS, "link", "source", "context",
                      "status", "order", "mehr", "pause", "resume", "stop", "reveal", "waiting", "why",
                      "work", "fix", "correct", "guide", "recheck")
        retry_job = None
        readers = not p.get("file_ids") and text.split() == ["!glad", "readers"]
        control = not plain and op in ("add", "pause", "resume", "stop", "interrupt", "reveal", "unrequest", "step", "order", "mehr")
        short = (plain and msg != root and not deferred
                 and (text.isnumeric() or text.lower() in ("ok", "ja", "nein", "stop")))
        if not deferred:
            if self.one("SELECT 1 FROM inbox WHERE id=?", msg):
                return
            follow = self.conversation and msg == root and (plain or op in follow_ups or op.startswith("@"))
            topic = projects.current_topic(self) if follow else root
            # A channel post goes to the conversation, not to a Git review in its thread.
            target = self.one(f"SELECT room FROM {'rooms' if follow else 'active_threads'} WHERE root=?", topic)
            saved = self.db.execute("SELECT stamp,room,last_job FROM received WHERE id=?", (msg,)).fetchone()
            if saved and (saved[0] != signature(p) or saved[1] != target):
                raise InvalidPost("Message or room changed")
            last = None if control or short else self.one(
                "SELECT json_extract(jobs,'$[#-1]') FROM pending JOIN active_threads USING(root) WHERE room=?", target)
            if saved:
                if last and last != saved[2]:
                    raise InvalidPost("Round changed")
                retry_job = saved[2]
            elif not readers:
                self.db.execute("INSERT INTO received VALUES(?,?,?,?,?)",
                                (msg, signature(p), p["create_at"], target, last))
                # A desktop round may have no pending post. A crash during lookup leaves
                # the command unbound, so a retry cannot pick up a newer round.
                if (control or short) and target:
                    try:
                        jobs = self.call("show", target)["jobs"]
                        retry_job = jobs[-1].get("job") if jobs else None
                    except (Blocked, OSError, ValueError, subprocess.SubprocessError):
                        pass
                    self.db.execute("UPDATE received SET last_job=? WHERE id=?", (retry_job, msg))
            if (control or short) and target and not retry_job:
                self.handled(msg)
                self.send(root, "notice-"+msg, "Runde unbekannt. Bitte den Befehl erneut senden.")
                return

        found = None
        if readers:
            # A second check would approve a different set of readers.
            if deferred or not self.handled(msg):
                return
            try:
                if saved or not -30000 <= now()-p["create_at"] <= 120000:
                    raise Blocked("Expired reader approval")
                found = self.channel.members()
                self.checked(root, msg, signature(p), found)
            except InvalidPost:
                raise
            except (Blocked, OSError, ValueError):
                print("Reader check failed. Send !glad readers again.", file=sys.stderr)
                # This one-time notice contains no room data. Check the same audience again.
                self.channel.reply(root, "Prüfung fehlgeschlagen. Bitte `!glad readers` erneut senden.",
                                   "notice-"+msg, readers=found)
                return
        else:
            self.checked(root, msg, signature(p))
        accepting = not plain and op == "work" and question.partition("|")[0].strip().lower() == "accept"
        answering = not plain and op == "work" and question.split(None, 1)[:1] == ["answer"]
        order = None
        if not deferred and not readers:
            # A status read may be retried. Consume the command before the first diff post.
            if ((accepting or answering) and msg != root and target and not p.get("file_ids")
                    and -30000 <= now()-p["create_at"] <= 120000):
                order = self.call("work", target, "status")
            # Commit before the first change, even if its reply never arrives.
            if not self.handled(msg):
                return
            if saved and not -30000 <= now()-p["create_at"] <= 120000:
                return
        if not text:
            self.send(root, "notice-"+msg, "Bitte eine Frage mit Textdateien senden. Bilder bitte beschreiben.")
            return
        if attached and (self.one("SELECT 1 FROM mobile WHERE root=?",root) or
                         not plain and not op.startswith("@") and op not in
                         ("chat","issue","review","brainstorm","solo","group","group-review","project",
                          "source","next","d20","mention",*addressing.SEATS)):
            self.send(root, "notice-"+msg, "Dieser Befehl nimmt keine Dateien an. Nichts gestartet.")
            return
        if found is not None:
            self.db.execute("BEGIN IMMEDIATE")
            try:
                self.db.execute("DELETE FROM readers")
                self.db.executemany("INSERT INTO readers VALUES(?)", [(i,) for i in found])
                self.db.commit()
            except Exception:
                self.db.rollback()
                raise
            self.channel.readers = found

        def say(body):
            if deferred:
                self.update(msg, root, signature(p), body, set())
                self.last.pop(msg, None)
            else:
                return self.send(root, "notice-"+msg, body)

        if not plain and op not in KNOWN and not op.startswith(("@", "https://github.com/")):
            closest = difflib.get_close_matches(op, COMMANDS, n=1)
            say("Unbekannter Befehl. " + (f"Meintest du `!glad {closest[0]}`? " if closest else "")
                + "Alle Befehle mit `!glad help all`.")
            return
        if not plain and op == "board":
            if msg != root or question not in ("", "off"):
                say("Bitte im Kanal !glad board oder !glad board off senden.")
                return
            self.board(msg, off=bool(question))
            return
        if not plain and op == "readers":
            names = ", ".join(addressing.safe("@"+self.channel.api("/users/"+i)["username"])
                              for i in sorted(self.channel.readers)[:20])
            say(f"Mitlesende im Kanal: {len(self.channel.readers)} ({names}). Sie sehen alles hier, "
                "auch den bisherigen Verlauf. Befehle und Reaktionen zählen nur von dir. Ändern sich die "
                "Mitglieder, hält der Dienst an, bis du wieder `!glad readers` sendest."
                if self.channel.readers else "Außer dir und dem Dienst liest hier niemand mit.")
            return
        if (not plain and op=="watch") or self.one("SELECT 1 FROM mobile WHERE root=?",root):
            if not -30000 <= now()-p["create_at"] <= 120000:
                say("Anfrage veraltet. Im Thread mit !glad status aktualisieren.")
                return
            self.mobile(p,root,"text" if plain else op,question,say)
            return
        if msg == root and not plain and (op in ("export", "adr", "neu", "name", "wechsel", "vergleich", "highlights", "punkte")
                                           or op == "reveal" and question):
            say("Bitte im Thread des Gesprächs senden.")
            return
        if accepting or answering:
            if not -30000 <= now()-p["create_at"] <= 120000:
                say("Anfrage veraltet. Bitte mit `!glad work` prüfen." if answering else "Anfrage veraltet. Bitte `!glad work accept` erneut senden.")
                return
            room = self.one("SELECT room FROM active_threads WHERE root=?",root)
            assignment.request(self,room,root,p,op,question,signature,say,order)
            return
        heard = self.call("intent", "--", text if plain else question) if text != "!glad" else {}
        issues = []
        if not plain and op == "issue":
            parts = question.split(None, 1)
            if len(parts) != 2 or msg != root:
                say("Bitte im Kanal senden: `!glad issue URL Frage`.")
                return
            issues = [parts[0]]
            op, question = "chat", parts[1]
        if plain and heard["why"] and not attached:
            reason = projects.explain(self, root, msg)
            if reason:
                say(reason)
                return
        if plain:
            op, question = "next", text
            if msg != root and self.quoted(root) and not attached:
                op = "ask"
            elif short and target and not attached:
                if saved:
                    jobs = self.call("show", target)["jobs"]
                latest = jobs[-1]
                if latest.get("forseti") == "step" and latest["state"] == "done" and not latest.get("step_stopped"):
                    step = steps.current(self, target)
                    if not step or step["job"] != retry_job:
                        say("Schritt nicht mehr verfügbar. Nichts gesendet.")
                        return
                    if step["open"] and steps.short_reply(step, text):
                        op = "step"
            # Reserve only simple visibility questions. Explicit model commands
            # always win, even for the same wording.
            if heard["visibility"] and not attached:
                op, question = "context", ""
            if heard["links"] and not attached:
                if re.fullmatch(r"https://github.com/[^/\s]+/[^/\s]+/(?:issues|pull)/[0-9]+", text):
                    say("Mit `!glad issue URL Frage` als Quelle laden. Noch nichts geladen.")
                    return
                op,question="link",text
        elif ((op in ("stell", "stelle", "link") and heard["links"]) or op.startswith("https://github.com/")):
            op, question = "link", text
        elif op == "link" and not question and (msg == root or not self.links(self.channel.get(root)["message"])):
            op = "context"
        elif op == "link" and (msg == root or question):
            say("Nutze !glad link mit GitHub-URL oder antworte auf den ursprünglichen Link mit !glad link.")
            return
        if (plain and text.startswith("@")) or (not plain and op.startswith("@")):
            op, question = "mention", text if plain else text.split(None, 1)[1]
        inventory = heard.get("inventory") and (plain and op == "next" or not plain and op == "chat")
        if (inventory and not attached and not issues) or (not plain and op == "repos"):
            op, question = "context", ""
        # A waiting question was accepted in time and may outlast a long round.
        if not deferred and now()-p["create_at"] > 120000 or p["create_at"] > now()+30000:
            say("Auftrag zu alt oder Uhrzeit abweichend. Bitte neu senden.")
            return
        if not plain and op == "repo":
            sources.command(self, root, question, say, lambda text: self.send(root, "source-"+msg, text))
            return
        if not plain and op == "tally":
            if question and (not re.fullmatch(r"[0-9]{1,10}", question) or not 1 <= int(question) <= 4294967295):
                say("Bitte eine positive Anzahl Tage angeben. " + TALLY_HELP)
                return
            data = self.call("tally", *(["--days", question] if question else []))
            for index, body in enumerate(tally_posts(data)):
                self.checked(root, msg, signature(p))
                self.send(root, f"tally-{msg}-{index}", body)
            return
        if plain and op=="next" and not attached and heard["intent"]:
            op="work"
        # A renewal carries a specific question. Until approved, a follow-up
        # must not silently go to the previous (possibly text-only) topic.
        info = op in ("help","context","status") and not question
        if not deferred and self.conversation and (info or op in ("next","d20","cancel",*addressing.SEATS,"mention","work","fix")):
            pending = projects.renewal(self, None if msg == root else root)
            if pending:
                origin, ticket = pending
                if op == "cancel":
                    projects.prepare(self,p,origin,None,op,question,say,signature)
                else:
                    say(projects.pending_notice(self,ticket))
                return
            if info and op != "context":
                selected = projects.channel_selection(self) if msg == root else root
                data = self.one("SELECT data FROM proposals WHERE root=?",selected)
                ticket = json.loads(data) if data else {}
                if ticket.get("attach") and ticket.get("ready") and projects.selection_current(self,ticket):
                    say(projects.pending_notice(self,ticket))
                    return
        if not deferred and op in ("next","d20","cancel",*addressing.SEATS,"mention"):
            selection = projects.channel_selection(self) if self.conversation and msg == root else None
            if self.conversation and msg == root and op in ("next","d20") and question:
                expired = None if attached else projects.expired_choice(self,selection)
                if expired:
                    previous, name = expired
                    projects.prepare(self,p,root,None,"renew-"+op,name,say,signature)
                    if self.one("SELECT 1 FROM proposals WHERE root=?",root):
                        self.db.execute("DELETE FROM proposals WHERE root=?",(previous,))
                    return
            if msg != root and op != "cancel":
                selection = root
            if selection:
                parent = self.one("SELECT room FROM active_threads WHERE root=?",selection)
                action = "cancel" if op == "cancel" else projects.reply_action(self,selection,question)
                if action == "choose":
                    say("Bitte zuerst die Nummer des Projekts wählen oder mit !glad cancel abbrechen.")
                    return
                if attached and action != "next":
                    say("Für Dateien bitte ein neues Gespräch oder Review mit der Frage starten.")
                    return
                if action != "next":
                    if op in (*addressing.SEATS,"mention"):
                        say("Zum Start des Projektgesprächs eine Frage an beide stellen. Danach kannst du Einzelne ansprechen.")
                        return
                    approved = projects.prepare(self,p,selection,parent,action,question,say,signature)
                    if approved:
                        self.start_review(approved,parent,root,p,say,order="d20" if op=="d20" else "round-robin")
                    return
        if plain and op == "next" and not attached and heard.get("closing") and not deferred:
            # A thumbs up on "passt" must not look like approval of waiting work.
            if target and self.one("SELECT 1 FROM work_threads WHERE room=? AND root=?",target,root):
                order = self.call("work",target,"status")
                if order["state"] in ("draft","complete","held","uncertain"):
                    say("Damit ist nichts freigegeben oder abgenommen. "+assignment.next_step(order))
                    return
            if not target or not self.call("show", target).get("awaiting_answer"):
                acknowledge = getattr(self.channel, "acknowledge", None)
                if acknowledge:
                    try:
                        self.checked(root, msg, signature(p))
                        acknowledge(msg)
                    except (Blocked, InvalidPost, OSError, ValueError):
                        pass
                return
        if plain and op == "next" and not attached and heard["usage"]:
            topic = projects.current_topic(self) if msg == root else root
            active = self.one("SELECT room FROM active_threads WHERE root=?",topic)
            if not active or not self.call("show",active)["launch"].get("project"):
                op, question = "help", ""
        if op == "groups":
            say(addressing.describe(self))
            return
        if op == "help" and question.lower() != "all":
            say(self.guide(root, msg == root, current=not plain))
            return
        if op == "defaults" and question.split(None, 1)[:1] == ["reset"]:
            name = question.split(None, 1)[1].strip() if len(question.split()) > 1 else ""
            name, _, now_word = name.partition(" ")
            project = self.projects.get(name)
            if not project:
                say("Mit `!glad defaults reset NAME` die Projektvorgaben zurücknehmen. Verfügbar: "
                    + (", ".join(self.projects) or "keine Projekte"))
                return
            # The engine binds the code to both states as shown and checks it again.
            word, _, code = now_word.strip().partition(" ")
            result = self.call("defaults", "--reset", "--repo", project["path"],
                               *(["--approve", code] if word == "jetzt" and code else ["--preview"]))
            if "approve" in result:
                show = lambda c: (", ".join(f"{k.upper()} {v}" for k, v in sorted((c.get("profiles") or {}).items()))
                                  + f" · {(c.get('limits') or {}).get('turns')} Antworten"
                                  + f"\n  Rollen: {json.dumps(c.get('roles') or {}, ensure_ascii=False)[:300]}"
                                  + f"\n  Wissenszugriff: {json.dumps(c.get('knowledge') or {}, ensure_ascii=False)[:300]}")
                say(addressing.safe(
                    f"**Vorgaben von {name} zurücknehmen?**\nJetzt (Projekt): {show(result['project'])}\n"
                    f"Danach (Home): {show(result['home'])}\n"
                    + ("Stand hat sich seit der Vorschau geändert.\n" if now_word.strip() else "")
                    + f"Die Projektdatei wird auf dem Host gesichert. Laufende Aufträge bleiben unverändert.\n"
                    f"Bestätigen mit `!glad defaults reset {name} jetzt {result['approve']}`."))
            elif result["reset"]:
                say(f"Projektvorgaben von {name} zurückgenommen, gesichert auf dem Host. "
                    "Gilt für neue Aufträge, laufende bleiben unverändert.")
            else:
                say(f"{name} nutzt bereits die Home-Vorgaben. Nichts zu tun.")
            return
        if op in ("defaults","help"):
            project = self.projects.get(question) if op == "defaults" and question else None
            if op == "defaults" and question and not project:
                say("Unbekanntes Projekt. Siehe !glad help.")
                return
            try:
                choice = self.defaults(project)
            except Blocked:
                say("Vorgaben nicht verfügbar. Beide Profile, Projekt und Limit mit gladsheim defaults prüfen.")
                return
            if op == "defaults":
                say("Neue Aufträge · " + self.describe(choice))
                return
            lines = [f"**Gladsheim** · {self.describe(choice)}"]
            if self.conversation:
                lines.append("Schreib einfach weiter. Im Kanal gilt das jüngste Thema, im Thread das jeweilige Gespräch. "
                             "Ein reines Danke startet keine Runde.")
            lines.append("Bis zu vier UTF-8-Textdateien zur Frage, zusammen 64 KiB. Keine Bilder. Entscheidungen triffst immer du.")
            groups = list(MANUAL)
            if self.projects:
                groups[1:1] = MANUAL_CODE
                # The engine decides which projects may be changed (gladsheim source allow).
                writable = sorted(n for n, v in getattr(self, "source_views", {}).items() if v.get("work"))
                lines.append("Projekte: " + ", ".join(self.projects) + " · Änderungen erlaubt: " + (", ".join(writable) or
                             "keines, Aufträge bleiben Probeläufe. Freigabe am Rechner mit `gladsheim source allow NAME --profile ...`"))
            else:
                lines.append("Kein Git-Projekt freigegeben. Für Code-Reviews richtet der Betreiber eine Kopie und einen Commit ein.")
            say("\n".join(lines) + "\n" + manual(groups))
            return
        # The newest *topic* stays current. Replies in older threads never
        # change that choice. Each channel follow-up gets its own reply thread.
        if self.conversation and msg == root and not deferred and op in follow_ups:
            topic = projects.current_topic(self)
            if topic:
                self.db.execute("INSERT INTO links VALUES(?,?,?)", (msg, topic, signature(p)))
                self.checked(root, msg, signature(p))
            elif plain and op == "next":
                op = "chat"
        room = self.one("SELECT room FROM active_threads WHERE root=?", root)
        if op == "add":
            parts = question.split(None, 1)
            seat = []
            if parts and re.fullmatch("[a-hA-H]", parts[0]):
                seat = ["--seat", parts[0].lower()]
                question = parts[1] if len(parts) == 2 else ""
            if not room or msg == root or not question or len(question.encode()) > 8192:
                say("Im Thread `!glad add Text` oder `!glad add B Text` mit bis zu 8192 UTF-8-Bytes senden.")
                return
            self.checked(root, msg, signature(p))
            try:
                view = self.call("--send-id", "mm-"+msg, "add", room, "--after", retry_job, *seat, "--", question)
            except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
                detail = getattr(error, "detail", "")
                reasons = {
                    "This room is paused": "Der Raum ist pausiert. Zuerst mit `!glad resume` fortsetzen.",
                    "This room is closed": "Der Raum ist geschlossen. Mit `!glad chat Frage` ein neues Gespräch beginnen.",
                    "Time is up": "Die Zeit ist abgelaufen. Mit `!glad mehr 24h` verlängern und die Frage neu stellen.",
                    "A running session": "Eine laufende Sitzung hält diesen Platz. In der nächsten Runde gezielt fragen.",
                    "An assignment": "Für diesen Auftrag gilt der freigegebene Text. Danach eine Korrektur vorbereiten.",
                    "This is a manual turn": "Diese Antwort entsteht manuell. Als nächste Frage mit `!glad next Text` senden.",
                    "This check": "Für diese Prüfung gilt der freigegebene Text. Eine neue Prüfung vorbereiten.",
                    "No fresh client": "Kein frisch gestarteter Client arbeitet gerade. Als nächste Frage mit `!glad next Text` senden.",
                    "Conversation changed": "Die Runde hat gewechselt. Mit `!glad status` prüfen.",
                }
                say(next((body for key, body in reasons.items() if key in detail),
                         "Ergänzung unbestätigt. Mit `!glad status` prüfen. Kein automatischer Neuversand."))
                return
            selected = view.get("added", [])
            body = additions(view["jobs"], selected)
            say(body or "Schon erhalten. Mit `!glad status` prüfen.")
            if body:
                self.last[msg] = digest(body), 0
                self.addition_posts[msg] = (room, root, signature(p), selected)
            return
        if op in ("work","fix","adjust","drop"):
            if (not self.projects and op in ("work", "fix") and question
                    and question not in ("pause", "resume", "stop")):
                say("Für Änderungen brauchst du ein Git-Review. Hier ist kein Projekt freigegeben. "
                    "Mit !glad context siehst du die verfügbaren Quellen. Kein Auftrag gestartet.")
                return
            try:
                assignment.request(self,room,root,p,op,question,signature,say)
            except Blocked as error:
                if "Red-green needs a configured project test" in getattr(error,"detail",""):
                    say("Rot-Grün braucht einen eingerichteten Projekttest. Der Auftrag bleibt unverändert.")
                    return
                say("Auftrag nicht bestätigt. Mit !glad work ansehen. Vorlage und Kriterien prüfen. Beschluss erforderlich oder !glad fix für eine direkte Korrektur.")
            return
        if op in ("invite","share","withdraw","grant","release"):
            say("Gladsheim arbeitet für eine Person. Andere lesen im Kanal mit; "
                "Mitglieder verwaltest du in Mattermost.")
            return
        if op == "context":
            if self.conversation and msg == root and not question:
                selected = projects.channel_selection(self)
                if selected:
                    ticket = json.loads(self.one("SELECT data FROM proposals WHERE root=?",selected))
                    if projects.selection_current(self,ticket):
                        say(sources.inventory(self) + f"\n**{ticket['name']}** ist ausgewählt. "
                            "Stelle deine Frage im Kanal oder im Auswahlthread. Noch kein neuer Checkout.")
                        return
            detailed = not inventory and (plain or words[1].lower() == "context")
            projects.offer(self, p, root, room, question, say, signature, detailed=detailed)
            return
        if op == "cancel" and self.call("cite","drop","--thread",self.thread(root))["dropped"]:
            say("Zitat verworfen. Kein Modell gestartet.")
            return
        if op == "inbox":
            if question and not re.fullmatch(r"[1-9][0-9]{0,5}",question):
                say("Für die erste Seite !glad inbox, danach z. B. !glad inbox 2.")
                return
            body = self.pending_threads(int(question or 1))
            for key, part in self.parts(f"inbox-{msg}", body):
                self.checked(root,msg,signature(p))
                self.send(root, key, part)
            return
        if op == "project" and question:
            parts = question.split()
            project = self.projects.get(parts[0],{})
            if attached or parts[1:2] in (["--base"], ["--template"], ["--criteria"], ["--test"], ["--issue"]) or (msg == root and "github_snapshot" in project):
                op = "source"
        if op in ("link","source","pick","start","refresh","cancel","back"):
            approved=projects.prepare(self,p,root,room,op,question,say,signature)
            if approved:
                self.start_review(approved,room,root,p,say)
            return
        if not room and msg != root and op == "retry" and not question:
            saved = self.db.execute("SELECT stamp,request FROM preparation WHERE root=?", (root,)).fetchone()
            original = self.channel.get(root)
            if not saved or signature(original) != saved[0]:
                say("Kein unveränderter Auftrag zum Wiederholen. Bitte neu starten.")
                return
            self.checked(root, root, saved[0])
            words = original["message"].strip().split(None, 2)
            if words[0] == "!glad":
                op, question = words[1].lower(), words[2].strip()
            else:
                op, question = "chat", original["message"].strip()
            retry = saved
        else:
            retry = None
        group = None
        selected_project = None
        if op in ("group", "group-review") and not room and (msg == root or retry):
            if op == "group-review":
                fields = question.split(None, 1)
                if len(fields) != 2 or fields[0] not in self.projects:
                    say("Freigegebenes Projekt aus !glad repos wählen. Beispiel: !glad group-review sample Installation | Frage")
                    return
                selected_project, question = fields
            group = self.call("choose-lineup","--",question)
            if group:
                question = group["question"]
            else:
                example = "group-review "+selected_project if selected_project else "group"
                say(f"Bitte eine Gruppe aus !glad groups wählen. Beispiel !glad {example} Installation | Frage")
                return
            op = "project" if selected_project else "chat"
        special = []
        if op == "advice":
            # Forseti runs on seat A or B, or on any profile named here.
            request = re.fullmatch(r"([aAbB]|[a-z]+:[\w.\-]+:[a-z]+)\s+(?:([^|]+)\|)?(.+)", question, re.S)
            if (room or not request or not request[3].strip() or len(question.encode()) > 8192):
                say("Neue Nachricht mit deinem Gedanken senden. Beispiel !glad advice B Welche Queue? "
                    "oder mit Ziel !glad advice B Ausfälle vermeiden | Welche Queue? "
                    "Statt B auch ein Modell, etwa claude:sonnet:high.")
                return
            advisor, goal, question = ((v or "").strip() for v in request.groups())
            special = ["--advice-goal=" + goal]
        if not room and ((msg != root and not retry) or op not in ("advice", "chat", "review", "project", "solo", "brainstorm")):
            say("Dieser Thread hat kein Gespräch. Starte ein neues Thema mit `!glad chat Frage`.")
            return
        busy = self.one("SELECT id FROM pending JOIN active_threads USING(root) WHERE room=?", room)
        if room:
            view = self.call("show", room)
            if retry_job and (not view["jobs"] or view["jobs"][-1]["job"] != retry_job):
                say("Die Runde hat inzwischen gewechselt. Nichts gesendet. `!glad status` zeigt den Stand.")
                return
            choice = self.launched(view)
            profiles = choice["pair"]
            can = view["can"]
            if op in ("export", "adr", "neu", "vergleich", "highlights", "punkte"):
                self.room_report(root, msg, signature(p), view, op, question, say)
                return
            if op == "name":
                parts = question.split(None, 1)
                if len(parts) != 2 or view["phase"] != "open" or view.get("purpose") not in ("chat", "brainstorm"):
                    say("In einem offenen Gespräch mit `!glad name B Skeptiker` einen Platz umbenennen.")
                    return
                try:
                    self.call("name", room, "--", parts[0].lower(), parts[1])
                except Blocked:
                    say("Platz und Namen prüfen. Eindeutigen Namen mit höchstens 24 Zeichen wählen.")
                    return
                say(addressing.safe(f"Platz {parts[0].upper()} heißt jetzt {parts[1]}. Der Verlauf bleibt erhalten."))
                return
            if op == "wechsel":
                if busy:
                    say(REFUSED["busy"])
                else:
                    self.change_group(p, root, room, question, say)
                return
            if op == "reveal" and question:
                self.partial_reveal(p, root, view, question.lower(), say)
                return
            if op == "waiting":
                self.point_card(root,room,msg,signature(p))
                return
            if op == "flag":
                m=re.fullmatch(r"[pP]([1-9][0-9]{0,5})(?:v([1-9][0-9]{0,5}))? +(environment|criterion|scope|defect) *\| *(.+)",question,re.S)
                if not m or not m[4].strip():
                    say("Beispiel !glad flag P1 environment | Testsystem fehlt")
                    return
                self.checked(root,msg,signature(p))
                try:
                    guard = self.point_guard(root,room,m)
                    record=self.call("flag",room,m[1],m[3],"--guard",guard,"--",m[4])
                except Blocked:
                    self.point_card(root,room,msg,signature(p),stale=True)
                    return
                note = f"P{m[1]} · {record['to']} · {record['next']}\nVermerkt. Keine Nachricht oder Modellanforderung ausgelöst.\n"
                self.point_card(root,room,msg,signature(p),prefix=note)
                return
            if op in ("adopt","clarify"):
                self.follow(p, root, msg, view, op, question, busy, say)
                return
            if op == "recheck":
                self.recheck(p, root, msg, room, profiles, question, busy, say)
                return
            if op == "revisit":
                if view["phase"] != "decided":
                    say("Bitte zuerst einen Beschluss festhalten.")
                    return
                self.checked(root,msg,signature(p))
                date = "none" if question.lower() == "ohne" else iso_day(question)
                try:
                    self.call("revisit",room,"--",date)
                except Blocked:
                    say(DATE_HINT)
                    return
                say("Wiedervorlage gelöscht." if date=="none" else "Wiedervorlage am " + addressing.safe(date))
                return
            if op in ("decide","why","confirm","reject","defer","fixed"):
                self.finding(op,question,view,root,msg,signature(p),busy,say)
                return
            if op in ("weiter","continue"):
                successor.command(self,p,root,msg,room,view,choice,question,say,signature)
                return
            if op=="correct":
                if can["edit"]!="ok" or not question or len(question.encode())>8192:
                    say("In einem offenen Gespräch mit !glad correct Text eine Korrektur vormerken.")
                    return
                self.checked(root,msg,signature(p))
                self.call("correction","set",room,"--origin",f"{msg}:{signature(p)}","--",question)
                self.advance(room)
                say("Korrektur als Entwurf in diesem Thread gespeichert. Kein Modell gestartet. Die aktuelle Runde bleibt unverändert. "
                    f"Danach mit !glad next reihum oder !glad w20 gewürfelt senden (Antworten: {len(profiles)}). "
                    "Mit !glad discard verwerfen.")
                return
            if op=="discard" and not question:
                self.call("correction","discard",room)
                say("Keine Korrektur mehr vorgemerkt. Nichts gesendet.")
                return
            if op=="interrupt" and not question:
                if not busy or can["interrupt"]!="ok":
                    say("Keine aktive offene Runde. Mit !glad status prüfen.")
                    return
                ids=json.loads(self.one("SELECT jobs FROM pending WHERE id=?",busy))
                self.checked(root,msg,signature(p))
                try:
                    self.call("interrupt",room,ids[-1])
                except Blocked:
                    say("Unterbrechung unbestätigt oder Runde bereits geändert. Bitte !glad status prüfen.")
                    return
                target,stamp=self.db.execute("SELECT root,stamp FROM pending WHERE id=?",(busy,)).fetchone()
                if not view.get("project_test") or self.one("SELECT receipt FROM outbox WHERE id=?", "test-"+room):
                    self.db.execute("DELETE FROM pending WHERE id=?",(busy,))
                self.last.pop(busy,None)
                self.update(busy,target,stamp,"Runde unterbrochen · Gespräch pausiert.",set())
                self.advance(room)
                say("Runde unterbrochen. Schon gesendete Anfragen können weiterlaufen. "
                    "!glad resume hebt nur die Pause auf. Dein Entwurf wird nicht gesendet.")
                return
            if op == "unrequest":
                fresh.withdraw(self, p, root, view, busy, say, signature)
                return
            if op == "status":
                details = ""
                if can["unrequest"] == "ok":
                    details += "\nStart der Einzelanfrage unklar. Erst prüfen, dann mit `!glad unrequest` zurückziehen. Kein automatischer Neustart."
                shown = False
                if busy:
                    ids, stage = self.db.execute("SELECT jobs,stage FROM pending WHERE id=?", (busy,)).fetchone()
                    # This reply stays in the thread, so it leaves out the step of the moment.
                    jobs = [dict(j, progress=None) for j in view["jobs"] if j["job"] in json.loads(ids)]
                    if [j["job"] for j in jobs] == json.loads(ids):
                        details = "\n" + self.activity(self.seated(choice, view), jobs, stage, view.get("paused"))[0]
                        shown = True
                if not shown and (record := additions(view["jobs"])):
                    details += "\n" + record
                if not shown and view.get("current_limits"):
                    details += "\n" + addressing.limit_text(view["current_limits"])
                checkpoint = self.checkpoint(self.call("progress",room))
                if (test := view.get("project_test")) and not test.get("running"):
                    details += "\n" + self.test_status(test)
                details+=self.publication_status(root,room,view)
                try:
                    draft=self.correction(room,root,view)
                    if draft:
                        details+="\nEntwurf · "+addressing.safe(draft)[:600]+"\n!glad next oder !glad w20 sendet an die Gruppe."
                except Blocked:
                    details+="\nKorrektur fehlt oder gehört zum vorherigen Stand. Mit !glad correct Text aktualisieren."
                revision = (view.get("material") or {}).get("project_revision")
                if revision and not shown:
                    details += "\nGit · " + revision[:12]
                if can["edit"] == "ok" and view["phase"] == "open" and view.get("first"):
                    details += "\nReihenfolge · " + standing(view)
                for seat, value, compacted in self.contexts(view, profiles):
                    details += f"\n{seat} · Kontext {value}"
                    if compacted:
                        details += " · Sitzung komprimiert"
                report = checkpoint+"\n"+self.describe(choice)+details+"\n"+build()
                for key, part in self.parts(f"status-{msg}", report):
                    self.checked(root, msg, signature(p))
                    self.send(root, key, part)
                return
            if op == "order":
                if question:
                    try:
                        view = self.call("order", room, question.lower())
                    except Blocked:
                        say("Nutze `!glad order gleichzeitig`, `!glad order reihum` oder `!glad order w20` in einem offenen Raum. "
                            "Englisch geht auch: `together`, `round-robin` (kurz `rr`), `d20`.")
                        return
                say("Reihenfolge · " + standing(view) + ". Gilt für jede Frage an die Gruppe, bis du sie änderst. "
                    "`!glad w20 Frage` würfelt einmalig.")
                return
            if op == "mehr":
                wanted = re.fullmatch(r"(?:(\d{1,3}))?(?:(?:^|\s+)(\d{1,3})\s*h)?", question)
                if not question or not wanted:
                    say(f"Noch {view['remaining']} Antworten. `!glad mehr 20` gibt 20 Antworten mehr, "
                        "`!glad mehr 24h` 24 Stunden, `!glad mehr 20 24h` beides.")
                    return
                self.checked(root,msg,signature(p))
                try:
                    self.call("extend",room,"--turns",wanted[1] or "0","--hours",wanted[2] or "0")
                except Blocked:
                    say("Nicht verlängert. Das geht in offenen Gesprächen ohne laufende Runde, "
                        "bis höchstens 100 Antworten und 30 Tage.")
                    return
                say("Verlängert. Nichts gesendet.\n" + self.checkpoint(self.call("progress",room)))
                return
            if op in ("pause", "resume") and not question:
                if can["edit"] != "ok":
                    say("Dieser Raum ist geschlossen.")
                    return
                if bool(view.get("paused")) != (op == "pause"):
                    try:
                        self.call(op, room)
                    except Blocked:
                        say("Statuswechsel nicht bestätigt. Bitte lokal prüfen.")
                        return
                if op == "pause":
                    self.advance(room)
                say("Pausiert. Laufende Anfragen können enden." if op == "pause" else
                    "Pause beendet. Es wurde kein neuer Auftrag gestartet.")
                return
            if op == "stop" and not question:
                self.call("stop", room)
                if busy:
                    target, stamp = self.db.execute("SELECT root,stamp FROM pending WHERE id=?", (busy,)).fetchone()
                    self.update(busy, target, stamp, "Runde gestoppt.", set())
                    self.last.pop(busy, None)
                if not view.get("project_test") or self.one("SELECT receipt FROM outbox WHERE id=?", "test-"+room):
                    self.db.execute("DELETE FROM pending WHERE id=?", (busy,))
                self.advance(room)
                say("Raum gestoppt. Bereits übermittelte Anfragen können weiterlaufen.")
                return
            if busy:
                # The engine keeps the place; this post is read again before it is sent.
                if plain and op == "next" and not deferred and len(text.encode()) <= 8192 and text != "-":
                    self.db.execute("INSERT OR IGNORE INTO queued VALUES(?)", (room,))
                    held = self.call("queue","put",room,"--origin",f"{msg}:{signature(p)}")
                    if held["queued"]:
                        say("⏳ Deine Rückfrage kommt nach dieser Runde dran.")
                        return
                    if held["reason"] in ("paused","blind"):
                        say(REFUSED[held["reason"]])
                        return
                say(REFUSED["paused" if can["queue"]=="paused" else "busy"])
                return
            if op == "reveal" and can["reveal"] != "revealed" and not question:
                if can["reveal"] != "ok":
                    say("Die Bewertungen sind noch unvollständig." if can["reveal"]=="busy" else REFUSED[can["reveal"]])
                    return
                self.checked(root, msg, signature(p))
                view = self.call("reveal", room)
                self.track(p, root, view["jobs"], "publish")
                missing=[f"P{point['number']} · {point_question(point)}" for point in view.get("points",[]) if point.get("missing_source")]
                if missing:
                    self.send(root,"missing-"+msg,"\n".join(missing))
                return
            if can["ask_one"] not in ("ok","budget"):
                say(REFUSED[can["ask_one"]])
                return
            if fresh.command(self, p, root, view, choice, op, question, say, signature):
                return
            guard = guide = None
            if op == "guide":
                question, guard, guide = self.guide_step(room, view, profiles, question, say) or (None, None, None)
                if not question:
                    return
                op = "next"
            if op in ("next","d20") and not question:
                try:
                    question=self.correction(room,root,view)
                except Blocked:
                    say("Entwurf fehlt oder wurde geändert. Mit !glad correct Text neu vormerken.")
                    return
                if not question:
                    say("Kein Entwurf für diesen Thread. Sende die Frage direkt mit !glad w20 Frage oder !glad next Frage.")
                    return
            if op == "mention":
                if self.quoted(root):
                    say("Zitat aktiv. Mit !glad argument Rolle den Empfänger wählen oder !glad cancel.")
                    return
                to = self.call("address",room,"--",question)
                if to:
                    op, question = to["seat"] or "next", to["question"]
                else:
                    say("Empfänger unklar. Wähle einen Namen oder den Buchstaben aus !glad context.")
                    return
            if op in ("quote","original","argument"):
                addressing.preview(self,root,view,op,question,say,p,signature)
                return
            count = 1
            if op == "ask" and not plain and re.match(r"(?i)(?:[a-h]\s+)?p\d+\b", question):
                self.ask_points(p, root, view, question, say)
                return
            if op == "ask":
                pin = addressing.request(self, root, view, p)
                if not pin:
                    say("Zitat fehlt, ist veraltet oder war noch nicht bestätigt. Bitte erneut mit !glad quote Rolle auswählen.")
                    return
                before, separator, suffix = question.rpartition("|")
                again = not plain and separator == "|" and suffix.strip() == "jetzt"
                if again:
                    question = before.strip()
                question = question or (view["jobs"][-1]["point"]["question"] if pin.get("repeat_question") else pin["question"])
                action = ["check",room,pin["source"],pin["seat"],"--paragraph",str(pin["paragraph"]),
                          "--after",pin["after"],"--material",pin["material"],*addressing.against(pin)]
                if again:
                    action.append("--again")
            elif op in ("forseti", "step") or op in tuple(addressing.SEATS):
                if op == "step":
                    planned = steps.plan(self, room, view, question, say)
                    if not planned:
                        return
                    seat, question, special = planned
                    if seat is None:
                        fresh.send(self, p, root, view, choice, special, ["answer", "--", question], say, signature)
                        return
                elif op == "forseti":
                    fields = question.split(None, 1)
                    if not fields or fields[0].lower() not in tuple(addressing.SEATS):
                        say("Wer soll zusammenfassen? Beispiel !glad forseti B oder !glad forseti A offene Risiken")
                        return
                    seat = fields[0].lower()
                    question = fields[1] if len(fields) == 2 else ""
                    special = ["--forseti"]
                else:
                    seat = op
                if seat not in addressing.active_seats(view):
                    say("Dieser Platz ist frei. Mit !glad context die Beteiligten anzeigen.")
                    return
                if op in ("forseti", "step") and any(x["seat"] == seat and x.get("session") for x in view["participants"]):
                    say("Dieser Platz gehört einer Sitzung. " + fresh.HELP)
                    return
                action = ["challenge", room, seat, "--shared-context", "--after", view["jobs"][-1]["job"]]
            elif op in ("next", "d20"):
                count = len(profiles)
                if can["ask"] != "ok":
                    say(REFUSED[can["ask"]])
                    return
                action = ["discuss", room, "--after", view["jobs"][-1]["job"],
                          "--order", "d20" if op == "d20" else view["next_order"]]
                if guard:
                    # The engine checks room, points and budget against the guide preview,
                    # the client the guide's rules right before sending (N23).
                    action += ["--guard", guard]
                    special = special + ["--guide", guide]
            else:
                say("Nutze `!glad next Frage` für die Gruppe oder `!glad help` für die Übersicht.")
                return
            if can["ask_one"] != "ok":
                say(REFUSED[can["ask_one"]])
                return
            opts = [*special, "--room-profiles"]
        else:
            spec = None
            if op == "project":
                parts = [selected_project, question] if selected_project else question.split(None, 1)
                spec = self.projects.get(parts[0]) if parts else None
                if not spec:
                    say("Projekt nicht freigegeben. Mit !glad help die verfügbaren Projekte anzeigen.")
                    return
                if "github_snapshot" in spec:
                    try:
                        if projects.missing(self, spec):
                            say(f"Gruppen brauchen eine lokale Kopie. Zuerst {parts[0]} im Terminal mit F8 herunterladen. Kein Start.")
                            return
                    except Blocked:
                        say("Öffentliche Quelle prüfen. Kein Start.")
                        return
                question = parts[1] if len(parts) == 2 else ""
                action = ["new", "--repo", spec["path"], "--revision", spec["revision"]]
            else:
                action = ["topic"] if op == "review" else ["chat"]
                if op == "brainstorm":
                    action.append("--brainstorm")
                elif op == "solo":
                    action.extend(["--member","A"])
            try:
                choice = self.defaults(spec, seats="" if group else "a" if op=="solo" else "ab")
            except Blocked:
                say("Kein Start. Profile, Projekt und Limit mit gladsheim defaults prüfen.")
                return
            label = {}
            if group:
                swapped = "".join(f" · nur dieser Start {seat.upper()} {group['pair'][addressing.SEATS.index(seat)]}"
                                  for seat in group["swaps"])
                choice = dict(choice, pair=group["pair"], source=addressing.safe(
                    group["name"] + (swapped + " · gespeicherte Gruppe unverändert" if swapped else "")))
            profiles = choice["pair"]
            if op == "advice":
                special += ["--advice-seats", str(len(profiles))]
                # M12: following the plan later starts with these recipients, whatever the defaults are then.
                label["advice"] = dict(choice)
                profiles = [advisor if ":" in advisor else profiles[addressing.SEATS.index(advisor.lower())]]
                choice = dict(pair=profiles, turns=1, hours=1,
                              source=f"Forseti ({advisor if ':' in advisor else advisor.upper()}) · {choice['source']}")
            label["source"] = choice["source"]
            if spec:
                label["project"] = dict(name=parts[0],revision=spec["revision"])
            count = len(profiles)
            if len(profiles)>choice["turns"]:
                say(f"Kein Start. Die Gruppe braucht {len(profiles)} Antworten, das Limit ist {choice['turns']}. Kleinere Gruppe wählen oder das Limit lokal anpassen.")
                return
            action.extend(["--budget", str(choice["turns"]), "--seconds", str(choice["hours"]*3600)])
            opts = [*special, *[arg for profile in profiles for arg in ("--profile", profile)],
                    "--launch", json.dumps(label, sort_keys=True)]
        if (not question and op not in ("forseti", "step")) or len(question.encode()) > 8192 or question == "-":
            say("Bitte sende eine Textfrage mit höchstens 8192 UTF-8-Bytes.")
            return
        self.checked(root, msg, signature(p))
        source = root if retry else msg
        source_stamp = retry[0] if retry else signature(p)
        payload = [question, question] if op == "review" else [question]
        if group:
            opts.extend(["--group-version",group["version"]])
            opts.extend(arg for seat in group["swaps"] for arg in ("--group-swap", seat))
        if not room and self.desktop:
            opts.extend(["--channel-origin",self.scope])
        args = ["--send-id", "mm-"+source, *opts, *action, "--", *payload]
        if attached or issues:
            files, errors = self.channel.files(p) if attached else ([], [])
            if errors:
                say("\n".join(errors) + "\nNichts gesendet.")
                return
            if room and len(question.encode()) + sum(len(f["text"].encode()) for f in files) > 65536:
                say("Frage und Dateien dürfen zusammen höchstens 64 KiB haben. Nichts gesendet.")
                return
            scope = "mm:message:" + msg if room else "mm:" + root
            try:
                pin = self.call("offer", "material", "--scope", scope, "--binding", digest(args),
                                *(["--issue", issues[0]] if issues else []),
                                *(["--files"] if files else []), "--", question, files=files)
            except (Blocked, OSError, subprocess.SubprocessError):
                say(projects.MATERIAL_ERROR)
                return
            self.checked(root, msg, source_stamp)
            if not room:
                # The question is still on the original post. Keep only the options.
                ticket = dict(origin=msg, stamp=source_stamp, room=None, remote=False,
                              args=args[2:-len(payload)], length=len(question), copies=len(payload), count=count)
                mode = "Unabhängiges Review" if op in ("review", "project") else "Gespräch"
                body = (addressing.secret_notice(pin) + projects.material_summary(pin)
                        + mode + " · " + self.describe(choice) + "\nFrage · " + addressing.safe(pin.pop("shown_request")[:1500])
                        + f"\nMit ✅ innerhalb von zehn Minuten oder `!glad start {pin['code']}` starten. "
                          "Verwerfen mit `!glad cancel`.")
                projects.card(self, root, ticket, pin, p, say, signature, body)
                return
            self.approvals.redeem(pin["code"], scope, digest(args)+"-"+pin["digest"])
            self.checked(root, msg, source_stamp)
            args[1] = "mm-files-" + pin["code"]
        if retry and digest(args) != retry[1]:
            say("Projektstand oder Empfänger geändert. Bitte einen neuen Auftrag erteilen.")
            return
        if retry:
            self.checked(root, root, source_stamp)
            self.db.execute("DELETE FROM preparation WHERE root=?", (root,))
        try:
            view = self.call(*args)
        except PreparationFailed as error:
            if room:
                raise
            self.checked(root, root, source_stamp)
            self.db.execute("INSERT OR REPLACE INTO preparation VALUES(?,?,?)",
                            (root, source_stamp, digest(args)))
            say(error.describe() + "\nNach der Korrektur im Thread mit `!glad retry` erneut starten.")
            return
        except Blocked as error:
            if getattr(error, "detail", "") == assignment.CODEX_LOGIN:
                say(assignment.CODEX_LOGIN)
                return
            if attached and "Room sources exceed" in getattr(error, "detail", ""):
                say("Mit den bisherigen Quellen sind höchstens acht Quellen und 64 KiB erlaubt. Nichts gesendet.")
                return
            repeat=re.search(r"Nothing changed since turn (\d+)",getattr(error,"detail",""))
            if op=="ask" and repeat:
                say(f"Seit Antwort {repeat[1]} hat sich nichts geändert. Für eine erneute Prüfung `!glad ask Frage | jetzt` senden.")
                return
            if room:
                current = self.checkpoint(self.call("progress",room))
                self.checked(root,msg,signature(p))
                say("Keine Startbestätigung. Vor erneutem Senden mit !glad status prüfen.\n"+current)
                return
            say("Auftrag nicht bestätigt. Bitte vor einem neuen Versuch den lokalen Stand prüfen.")
            return
        if not room:
            self.bind(root,view["id"],source_stamp,False,aside=op=="advice")
        if room and op in ("next","d20") and not plain and len(words)==2:
            self.call("correction","discard",room)
        self.started(p,root,view,count,say)
        if room:
            # Whatever was sent, the quote belonged to the state before it.
            self.call("cite","drop","--thread",self.thread(root))

    def start_material(self, ticket, original, root, p, say):
        pin = ticket["pin"]
        question = original["message"].strip()[-ticket["length"]:]
        args = ["--send-id", "mm-"+ticket["origin"], *ticket["args"], *([question]*ticket["copies"])]
        self.approvals.redeem(pin["code"], "mm:"+root, digest(args)+"-"+pin["digest"])
        self.checked(root, ticket["origin"], ticket["stamp"])
        self.checked(root, p["id"], signature(p))
        args[1] = "mm-sources-" + pin["code"]
        view = self.call(*args)
        self.bind(root, view["id"], ticket["stamp"], False)
        self.started(p, root, view, ticket["count"], say)

    def start_review(self,approved,parent,root,p,say,*,order="round-robin"):
        path,pin,question,ticket=approved
        choice=pin["choice"]
        opts=[arg for profile in choice["pair"] for arg in ("--profile",profile)]
        stamp=signature(self.channel.get(root))
        self.checked(root,p["id"],signature(p))
        selection = ticket["selection_root"]
        self.checked(selection,ticket["origin"],ticket["stamp"])
        order = ticket.get("renewal",order)
        opening = ["project-chat","--order",order] if ticket.get("discussion") else ["new"]
        approval_stamp=signature(p)
        label = dict(source=choice["source"],project=dict(name=pin["name"],revision=pin["revision"]))
        opts.extend(["--launch",json.dumps(label,sort_keys=True)])
        if self.desktop:
            opts.extend(["--channel-origin",self.scope])
        template = choice.get("template")
        if template:
            opts.extend(["--guide", template["name"]+"="+template["sha256"]])
        token = "mm-sources-"+pin["code"] if pin.get("material") else "mm-"+ticket["preview"]
        args=["--send-id",token,*opts,*opening,"--repo",path,
              *(["--template",template["name"]] if template else []),
              *(["--criteria",ticket.get("criteria", choice["criteria"])] if choice.get("criteria") else []),
              *(["--test="+pin["test"]["stamp"]] if "test" in pin else []),
              *(["--base",pin["base"]] if "base" in pin else []),
              "--revision",pin["revision"],"--budget",str(choice["turns"]),
              "--seconds",str(choice["hours"]*3600),"--",question]
        try:
            view=self.call(*args)
        except PreparationFailed as error:
            ticket.pop("pin",None)
            ticket.pop("asked",None)
            ticket.pop("criteria",None)
            self.db.execute("INSERT INTO proposals VALUES(?,?)",(selection,json.dumps(ticket)))
            say(error.describe()+"\nMit !glad refresh erneut prüfen.")
            return
        except (Blocked,OSError,ValueError,subprocess.SubprocessError) as error:
            if getattr(error, "detail", "") == assignment.CODEX_LOGIN:
                say(assignment.CODEX_LOGIN)
                return
            # A missing CLI response may hide an accepted review. Never resend.
            view=None
            if self.desktop and opening==["new"]:
                try:
                    view=self.call("--confirm-review",*args)
                except (Blocked,OSError,ValueError,subprocess.SubprocessError):
                    pass
            if view is None:
                say("Start nicht bestätigt. Bitte im Terminal die beiden Aufträge und den "
                    "Freigabestand prüfen. Nicht erneut senden.")
                return
            self.checked(root,p["id"],approval_stamp)
            self.checked(selection,ticket["origin"],ticket["stamp"])
            self.checked(selection,ticket["trigger"],ticket["trigger_stamp"])
            card=self.channel.get(ticket["preview"])
            expected=self.one("SELECT stamp FROM previews WHERE post=? AND root=? AND consumed=1",
                              ticket["preview"],selection)
            spec=self.projects.get(pin["name"])
            if (signature(self.channel.get(root))!=stamp or signature(card)!=expected
                    or card.get("root_id")!=selection or card.get("user_id")!=self.channel.bot
                    or not spec or projects.take(self,selection,pin,ticket["asked"],"--selected","--hold")):
                raise Blocked("Approval changed while checking the receipt")
        promote = selection if ticket.get("channel") else None
        self.bind(root,view["id"],stamp,bool(parent),promote=promote)
        if "launch" not in view:
            view=self.call("show",view["id"])
        self.started(p,root,view,2,say)

    def thread(self, root):
        """This channel's name for a thread in the engine."""
        return f"mm:{self.scope}:{root}"

    def quoted(self, root):
        pin = self.call("cite", "show", "--thread", self.thread(root))
        # An uncertain preview must never turn a question into a group round.
        return pin.get("refused") != "none"

    def links(self, text):
        return self.call("intent","--",text)["links"]

    def bind(self,root,room,stamp,child,*,promote=None,aside=False):
        origin = signature(self.channel.get(promote)) if promote else None
        self.db.execute("BEGIN IMMEDIATE")
        try:
            if aside:
                self.db.execute("INSERT INTO asides VALUES(?)",(room,))
            if promote:
                # The selection card becomes the new channel topic. Its first
                # question may also have its own top-level post and thread.
                self.db.execute("DELETE FROM links WHERE root=?", (promote,))
                self.db.execute("INSERT INTO rooms VALUES(?,?,?)",(promote,room,origin))
                if root != promote:
                    self.db.execute("INSERT INTO links VALUES(?,?,?)",(root,promote,stamp))
            elif child:
                self.db.execute("INSERT OR REPLACE INTO review_threads VALUES(?,?)",(root,room))
            else:
                self.db.execute("INSERT INTO rooms VALUES(?,?,?)",(root,room,stamp))
            self.db.commit()
        except Exception:
            self.db.rollback()
            raise

    @staticmethod
    def test_status(test):
        if test.get("running"):
            return "Projekttest läuft"
        if test.get("interrupted"):
            return "Projekttest nicht abgeschlossen. Kein automatischer Neustart."
        if test.get("summary", "").startswith("Project test permission"):
            return "Projekttest nicht ausgeführt. Die Freigabe wurde geändert oder zurückgezogen."
        if test.get("summary", "").startswith("Test could not run"):
            return "Projekttest konnte nicht starten. Bitte am Rechner prüfen."
        removed = " · Mögliche Zugangsdaten entfernt" if "Possible secrets removed" in test.get("summary", "") else ""
        return "Projekttest · " + ("bestanden" if test["passed"] else "nicht bestanden") + removed

    def started(self,p,root,view,count,say):
        if view.get("notice"):
            if view.get("project_test") and len(view["jobs"]) == count:
                self.track(p, root, view["jobs"], "test")
            if "Codex sandbox check failed" in view["notice"]:
                say("Auftrag gespeichert. " + assignment.CODEX_SANDBOX + " Vor einem neuen Versuch den Stand prüfen.")
                return
            if view["can"]["unrequest"] == "ok":
                say("Start unklar. Bitte lokal prüfen, mit `!glad unrequest` zurückziehen. Kein automatischer Neustart.")
            else:
                say("Auftrag gespeichert. Start unklar, bitte lokal prüfen. Kein automatischer Neustart.")
            return
        jobs = view["jobs"][-count:]
        stage = "blind" if view["phase"] == "blind" else "publish"
        self.track(p, root, jobs, stage)
        if view.get("project_test", {}).get("running"):
            say("Projekttest läuft. Mit `!glad pause`, `!glad interrupt` oder `!glad stop` abbrechen.")
            return
        note = self.activity(self.seated(self.launched(view), view), jobs, stage)[0]
        if stage == "blind":
            note += "\nBitte hier im Thread bleiben und mit !glad reveal aufdecken."
        say(note)

    def track(self, p, root, jobs, stage):
        self.db.execute("INSERT INTO pending VALUES(?,?,?,?,?)",
                        (p["id"], root, signature(p), json.dumps([j["job"] for j in jobs]), stage))

    def advance(self, room):
        """The engine says whether the waiting question may go now or was dropped.
        One attempt only. The pinned post is read again before spending turns."""
        turn = self.call("queue","take",room)
        if turn and turn.get("waiting"):
            return
        self.db.execute("DELETE FROM queued WHERE room=?", (room,))
        if not turn:
            return
        msg, _, stamp = turn["origin"].partition(":")
        try:
            post = self.channel.get(msg)
            if signature(post) != stamp:
                print("Discarded changed follow-up.", file=sys.stderr)
            elif turn["ready"]:
                self.incoming(post, deferred=True)
            else:
                self.update(msg, post.get("root_id") or msg, stamp,
                            "Rückfrage verworfen. Die Runde wurde unterbrochen oder blieb unvollständig.", set())
                self.last.pop(msg, None)
        except (Blocked, OSError, ValueError):
            print("Could not continue with the waiting question.", file=sys.stderr)

    def room_status(self, root, msg, stamp, ids):
        receipt = self.one("SELECT receipt FROM outbox WHERE id=?", "notice-"+msg)
        old = self.db.execute("SELECT msg,stamp,jobs,receipt,completed FROM room_status WHERE root=?", (root,)).fetchone()
        # Reveal publishes the same turns without creating another status post.
        if not receipt and old and old[2] == ids:
            return old[0], old[1]
        if receipt and (not old or old[0] != msg):
            # Record the new post first. A lost delete response ends the attempt.
            self.db.execute("INSERT OR REPLACE INTO room_status VALUES(?,?,?,?,?,NULL)",
                            (root,msg,stamp,ids,receipt))
            if old and old[4] and old[3] != receipt:
                previous, _, _, post, completed = old
                try:
                    self.checked(root, msg, stamp)
                    self.channel.progress_post(root, msg, receipt)
                    recorded = self.channel.progress_post(root, previous, post)
                    if digest(recorded["message"]) == completed:
                        self.channel.api("/posts/"+post, method="DELETE")
                except (Blocked, OSError, ValueError):
                    print("Previous status kept. Check delete permission.", file=sys.stderr)
        return msg, stamp

    @staticmethod
    def contexts(view, profiles):
        for seat in addressing.SEATS[:len(profiles)]:
            latest = next((j for j in reversed(view["jobs"]) if j["seat"] == seat), {})
            run = latest.get("native") or {}
            context = run.get("context") or {}
            value = "–"
            if context.get("window"):
                if context.get("percent") is not None:
                    value = f"{context['percent']} %"
                value += f" von {context['window']}"
            yield seat.upper(), value, run.get("compacted")

    def summary(self, view, choice, jobs, stage):
        materials = dict.fromkeys(self.turn_material(choice,j) for j in jobs)
        remaining = view["remaining"]
        lines = [("Noch eine Antwort" if remaining == 1 else f"Noch {remaining} Antworten") + "".join(materials)]
        item = view["round"].get("waiting") or {}
        kind = item.get("kind")
        if stage == "blind":
            lines.append("Bewertungen aufdecken · `!glad reveal`")
        elif kind == "assignment":
            lines.append({"complete":"Auftrag abnehmen · `!glad work accept`",
                          "draft":"Auftrag zur Freigabe prüfen · `!glad work`"}.get(item["status"],"Auftrag prüfen · `!glad work`"))
        elif kind == "forseti":
            lines.append("Entscheidung bei Forseti · `!glad step`")
        elif kind == "point":
            lines.append("Offener Punkt · `!glad waiting`")
        elif kind == "clarify":
            lines.append("Rückfrage von Forseti · `!glad clarify Antwort`")
        elif kind == "question":
            lines.append("Offene Frage · `!glad next Antwort`")
        limits = [dict(n, seat=addressing.name(j)) for j in jobs for n in j.get("limits", [])]
        for extra in (additions(jobs), addressing.limit_text(limits)):
            if extra:
                lines[0] += " · " + " · ".join(extra.splitlines())
        if stage == "blind":
            return "\n".join(lines)
        context = [f"{seat} {value}" for seat, value, _ in self.contexts(view, choice["pair"]) if value != "–"]
        if context:
            lines.append("Kontext · " + " · ".join(context))
        return "\n".join(lines)

    def deliver(self, msg, root, stamp, ids, stage):
        room = self.one("SELECT room FROM active_threads WHERE root=?", root)
        selected = json.loads(ids)
        view = self.call("round", room, *selected)
        test = view.get("project_test")
        if test and view["jobs"][0]["job"] in selected:
            if test.get("running"):
                return
            key = "test-" + room
            if not self.one("SELECT receipt FROM outbox WHERE id=?", key):
                self.checked(root, msg, stamp)
                command = addressing.safe(json.dumps(test["command"], ensure_ascii=False))
                output = "\n".join("> " + addressing.safe(line) for line in test["output"][-2000:].splitlines())
                self.send(root, key, self.test_status(test) + " · " + command + "\n" + output)
            if stage == "test" or test.get("interrupted") and (view.get("paused") or view["phase"] == "stopped"):
                if stage != "test":
                    self.update(msg, root, stamp, "Projekttest abgebrochen.", set())
                self.db.execute("DELETE FROM pending WHERE id=?", (msg,))
                self.last.pop(msg, None)
                return
        choice = self.seated(self.launched(view), view)
        jobs = [j for j in view["jobs"] if j["job"] in selected]
        failed = view["round"]["state"] == "failed"
        finished = view["round"]["state"] == "finished"
        status, origin = self.room_status(root, msg, stamp, ids)
        ready = [j for j in jobs if j["state"] == "done"]
        protected = any(j.get("limits") or j.get("additions") or j.get("failure") or j.get("stop_worker")
                        or j.get("login_required") or j.get("tool_issue") for j in jobs)
        if failed:
            self.update(status, root, origin, *self.activity(choice, jobs, stage, end="abgebrochen"))
        elif stage == "blind" and not finished:
            self.update(status, root, origin, *self.activity(choice, jobs, stage, view.get("paused")))
            return

        def check_source():
            try:
                self.checked(root, msg, stamp)
            except InvalidPost:
                if failed or finished:
                    self.last.pop(msg, None)
                    self.db.execute("DELETE FROM pending WHERE id=?", (msg,))
                raise

        limits = [dict(n, seat=addressing.name(job))
                  for job in jobs for n in job.get("limits", [])]
        if failed:
            note = {"start_unknown": "Zustellung unklar. Bitte lokal prüfen. Mit `!glad unrequest` zurückziehen. Kein automatischer Neustart.",
                    "withdrawn": "Einzelanfrage zurückgezogen. Kein automatischer Neustart."}.get(
                view["round"]["reason"], "Runde unvollständig. Bitte lokal prüfen. Kein automatischer Neustart.")
            problems = []
            for job in jobs:
                reason = {"sandbox": assignment.CODEX_SANDBOX,
                          "empty": "Der Client hat leer geantwortet.",
                          "timeout": "Der Client hat nicht mehr reagiert."}.get(job.get("failure"))
                if not reason and job.get("login_required"):
                    reason = "Der Client braucht eine neue Anmeldung."
                if reason:
                    problems.append(f"{addressing.name(job)} · {reason}")
            if problems:
                if view["round"]["reason"] == "incomplete":
                    note = "Bitte lokal prüfen. Kein automatischer Neustart."
                note = "\n".join(problems + [note])
            if limits:
                note = addressing.limit_text(limits) + "\n" + note
            key = "failed-"+msg
        elif stage == "blind":
            visible = self.update(status, root, origin, self.summary(view, choice, jobs, stage), set())
            fallback = addressing.limit_text(limits) + "\n" if limits and not visible else ""
            key = "ready-"+msg
            note = self.call_owner(fallback + "Bewertung abgeschlossen. Mit `!glad reveal` gemeinsam aufdecken."
                      + (" Mit !glad back zurück zur Diskussion." if self.one("SELECT room FROM review_threads WHERE root=?",root) else ""))
        else:
            if view["phase"] != "open" or not all(j.get("answer") for j in ready):
                raise Blocked("Unpublished reply")
            for j in ready:
                seat = addressing.name(j)
                label = (j["voice"]["profile"] if j.get("voice") else
                         choice["pair"][addressing.SEATS.index(j["seat"])])
                label = label.split()[0] if label.startswith("Sitzung") else label
                body = steps.published(self, room, j) or addressing.safe(j["answer"]) + self.forseti_note(room, j)
                for point in view.get("points", []):
                    if point.get("source") == j["job"] and point.get("place_note"):
                        body += f"\n\nP{point['number']} · Absatz {point['paragraph']} · " + addressing.safe(place_note(point["place_note"]))
                for link in j.get("point_questions", []):
                    part = f"Absatz {link['paragraph']}" if link.get("paragraph") else "gesamte Antwort"
                    body += f"\nP{link['number']} · {part}"
                body += addressing.details(j)
                if j.get("tool_issue"):
                    body = TOOL_WARNING + "\n\n" + body
                index = view["jobs"].index(j)+1
                role = " · "+addressing.safe(j["role"]) if j.get("role") else ""
                checkout = self.turn_material(choice, j)
                head = f"**{seat}**{role} · `{label}`{checkout} · Antwort {index}\n\n"
                first = addressing.limit_text(j["limits"]) + "\n" if j.get("limits") else ""
                prefix = f"{msg}-{j['job']}"
                for key, part in self.parts(prefix, body, head=head, first=first):
                    if self.one("SELECT receipt FROM outbox WHERE id=?", key):
                        continue
                    check_source()
                    try:
                        self.publish_answer(root, room, j["job"], key, part)
                    except Blocked:
                        # Old first posts omitted limits when the status already showed them.
                        # The recorded intent only allows recovery of an exact match.
                        if not first or key != prefix+"-0":
                            raise
                        self.send(root, key, head + part.removeprefix(head + first))
        if not failed and not finished:
            live = any((j.get("progress") or {}).get("partial") for j in jobs)
            self.update(status, root, origin, *self.activity(choice, jobs, stage, view.get("paused"), live=True), live=live)
            return
        if finished and stage == "publish":
            if view.get("criterion_table") and any(j["job"] in selected for j in view["jobs"][:len(view["participants"])]):
                table = addressing.criterion_table(view["criterion_table"])
                for key, part in self.parts("criteria-"+msg, table):
                    check_source()
                    self.send(root, key, part)
            body = self.summary(view, choice, jobs, stage)
            if self.update(status, root, origin, body, set()) and not protected:
                # All chunks have receipts. Only this exact finished status can be removed.
                self.db.execute("UPDATE room_status SET completed=? WHERE root=? AND msg=?", (digest(body),root,status))
        self.last.pop(status, None)
        # A missing notice receipt must never keep a finished round busy.
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            if failed or stage == "blind":
                self.db.execute("INSERT INTO notices(id,root,msg,stamp,body) VALUES(?,?,?,?,?)", (key, root, msg, stamp, note))
            self.db.execute("DELETE FROM pending WHERE id=?", (msg,))

    def board(self, msg=None, *, off=False):
        saved = self.db.execute("SELECT post,checked FROM board WHERE scope=?", (self.scope,)).fetchone()
        if not msg and (not saved or now()-saved[1] < 60000):
            return
        self.channel.check()
        old = None
        if saved:
            try:
                old = self.channel.get(saved[0])
                if old["user_id"] != self.channel.bot:
                    old = None
            except InvalidPost:
                pass  # Deleting the post ends the overview.
            if old:
                self.db.execute("UPDATE board SET checked=? WHERE scope=?", (now(), self.scope))
            else:
                self.db.execute("DELETE FROM board WHERE scope=?", (self.scope,))
                if not msg:
                    return

        def patch(text):
            self.channel.api(f"/posts/{old['id']}/patch", {"message":text}, method="PUT")

        if off:
            if old:
                patch("Übersicht beendet.")
            else:
                self.send(msg, "notice-"+msg, "Keine Übersicht aktiv.")
            self.db.execute("DELETE FROM board WHERE scope=?", (self.scope,))
            return
        body = self.board_text()
        if not msg:
            if old["message"] != body:
                patch(body)
            return
        if old:
            patch("Die Übersicht ist umgezogen. Sie steht jetzt weiter unten im Kanal.")
        post = self.channel.start_thread(body, "board-"+msg)
        self.db.execute("INSERT OR REPLACE INTO board VALUES(?,?,?)", (self.scope, post, now()))

    def board_text(self):
        roots = {room:(root,stamp) for room,root,stamp in self.db.execute("""
            SELECT room,root,stamp FROM active_threads
            WHERE root=topic OR room IN (SELECT room FROM review_threads)""")}
        args = ["--scope",self.scope] if self.desktop else []
        data = self.call("board", *args, *roots)
        links = {}
        lines = ["**Übersicht** · Du kannst diesen Beitrag anheften."]
        for group, title in (("waiting","Wartet auf dich"), ("running","Läuft gerade"), ("finished","Zuletzt fertig")):
            entries = []
            for item in data[group]:
                root, stamp = roots[item["id"]]
                if root not in links:
                    try:
                        self.checked(root, root, stamp)
                        links[root] = self.channel.permalink(root)
                    except InvalidPost:
                        links[root] = None
                if not links[root]:
                    continue
                kind = item["kind"]
                if group == "running":
                    role = {"writer":"Umsetzung","reviewer":"Prüfung"}.get(item.get("role"), "Auftrag" if kind=="assignment" else "Runde")
                    start = time.strftime("%d.%m. %H:%M",time.localtime(item["since"]))
                    step = addressing.step_text(item, False) if item.get("steps") else "0 Schritte"
                    action = f"{role} seit {start} · {step} · abwarten"
                elif group == "finished":
                    action = {"blind":"aufdecken","complete":"abnehmen","accepted":"Übernahme prüfen",
                              "decided":"Beschluss lesen"}.get(kind,"Antworten lesen")
                else:
                    action = {"point":f"P{item.get('number')} entscheiden", "decision":"Beschluss prüfen",
                              "reveal":"aufdecken", "forseti":"Schritt beantworten",
                              "assignment":"Auftrag prüfen · "+ORDER.get(item.get("status"),"")}[kind]
                    if item.get("due"):
                        action = "fällig · " + action
                question = addressing.safe(item["question"]).replace("[","(").replace("]",")").replace("\\","/")
                entries.append(f"- [{question}]({links[root]}) · {action}")
            if entries:
                lines += ["", f"**{title}**", *entries]
        if data["more"]:
            lines.append(f"und {data['more']} weitere, siehe !glad inbox")
        if len(lines)==1:
            lines.append("Gerade ist nichts offen.")
        return "\n".join(lines)

    def pending_threads(self,page):
        # Only consult rooms with a live channel binding. Ordinary channel
        # follow-ups are aliases and must not multiply a room's entries.
        bound = [row[0] for row in self.db.execute("SELECT DISTINCT room FROM active_threads")]
        due = [room for i in range(0,len(bound),100) for room in self.call("due-rooms", *bound[i:i+100])]
        roots = self.db.execute("""
            SELECT a.root,a.room,a.stamp FROM active_threads a
            JOIN rooms i ON i.root=a.topic
            WHERE a.root=a.topic OR a.room IN (SELECT room FROM review_threads)
            ORDER BY a.room IN (SELECT value FROM json_each(?)) DESC,i.rowid DESC,a.root LIMIT 9 OFFSET ?
        """,(json.dumps(due),(page-1)*8)).fetchall()
        lines = []
        skipped = 0
        for root,room,stamp in roots[:8]:
            try:
                self.checked(root,root,stamp)
                if self.desktop and self.call("show",room).get("mattermost") != self.scope:
                    raise Blocked("Wrong audience")
                every = self.call("waiting",room)["items"]
                # Points returned to the operator or implementer wait on them; the
                # thread stays listed so they can be found when one person holds every role.
                items = [i for i in every if i.get("with","me")=="me"]
                elsewhere = len(every)-len(items)
                if not every:
                    continue
                link = self.channel.permalink(root)
                posted = self.channel.get(root)
                if signature(posted) != stamp:
                    raise Blocked("Changed thread")
                when = time.strftime("%d.%m.%Y %H:%M %Z",time.localtime(posted["create_at"]/1000))
            except (Blocked,OSError,ValueError):
                skipped += 1
                continue
            # Owner decision 18.12.: the overview shows the occasion (question) of each point.
            # Claim, evidence and reasons stay in the thread.
            points = []
            # Own points first; returned ones follow, marked, with their occasion too.
            ordered = items + [i for i in every if i.get("with","me")!="me"]
            ordered.sort(key=lambda i: not i.get("due"))
            for item in ordered[:8]:
                if item.get("kind") == "decision":
                    points.append("  Beschluss" + revisit_label(item) + " · `!glad weiter Frage` · `!glad revisit Datum` oder `!glad revisit ohne`")
                    continue
                age = since(item.get("age",0))
                if item.get("kind") == "reveal":
                    points.append(f"  Bewertung abgeschlossen · {age} · `!glad reveal`")
                    continue
                if item.get("kind") == "assignment":
                    points.append(f"  Auftrag · {ORDER.get(item['status'],item['status'])} · {age}")
                    continue
                if item.get("kind") == "forseti":
                    points.append(f"  Forseti · {age} · " + addressing.safe(item["question"])[:160])
                    continue
                ref = f"P{item['number']}"
                if item.get("with","me") != "me":
                    ref += " [" + {"operator":"Betrieb","implementer":"Umsetzung"}.get(item["with"],"anderswo") + "]"
                if item["version"] != 1:
                    ref += f"v{item['version']}"
                if item["status"] == "deferred":
                    ref += " vertagt" + revisit_label(item)
                if not item["ready"]:
                    ref += " (wartet)"
                question = point_question(item).replace("\n", " ")[:160]
                points.append(f"  {ref}" + (f" · {question}" if question else "") + f" · {age}")
            if len(ordered)>8:
                points.append(f"  +{len(ordered)-8} weitere")
            title = " ".join(every[0].get("room", "").split())
            if len(title) > 60:
                title = title[:59] + "…"
            title = re.sub(r"([\\`*_{}\[\]()<>#+!|~])", r"\\\1", addressing.safe(title))
            lines.append(f"[{title or 'Thread'} · {when}]({link})"
                         + (f" · {elsewhere} bei Betrieb oder Umsetzung" if elsewhere else "")
                         + "".join("\n" + p for p in points))
        if not lines:
            lines.append("Keine offenen Punkte in den geprüften Threads dieser Seite.")
        if skipped:
            lines.append(f"{skipped} Threads nicht verifizierbar. Übersicht unvollständig.")
        if len(roots)>8:
            lines.append(f"Ältere Threads: !glad inbox {page+1}")
        elif page>1:
            lines.append("Zurück mit !glad inbox")
        return (f"**Wartet auf mich · Seite {page}**\n" + "\n".join(lines)
                + "\nIm jeweiligen Thread: !glad waiting zeigt Optionen und Folgen, !glad why die Belege, "
                  "dann !glad confirm, !glad reject, !glad defer oder !glad fixed.")

    def ask_points(self, post, root, view, text, say):
        match = re.fullmatch(r"(?i)(?:([a-h])\s+)?(p[1-9]\d*(?:\s+p[1-9]\d*)*)(?:\s*\|\s*(.*?))?(?:\s+jetzt ([0-9a-f]{10}))?", text, re.S)
        if not match:
            say("Beispiel: !glad ask P1 P3 | Welche Belege gibt es?")
            return
        seat, numbers, question, code = match.groups()
        seat = (seat or "a").lower()
        msg = post["id"]
        chosen = set(numbers.upper().split())
        for point in view.get("points", []):
            if f"P{point['number']}" in chosen:
                for source in (point, point.get("against") or {}):
                    if source and not any(j["job"] == source.get("source") and addressing.published(self, j) for j in view["jobs"]):
                        say("Bitte nur bereits im Thread veröffentlichte Aussagen auswählen.")
                        return
        args = ["check",view["id"],",".join(numbers.upper().split()),seat,"--after",view["jobs"][-1]["job"]]
        self.checked(root,msg,signature(post))
        if code:
            try:
                sent = self.call("--send-id","mm-"+msg,"--room-profiles",*args,"--approve",code,"--",question or "")
            except Blocked:
                say("Freigabe oder Start nicht bestätigt. Mit !glad status prüfen und bei Bedarf neu anzeigen.")
                return
            self.started(post,root,sent,1,say)
            self.call("cite","drop","--thread",self.thread(root))
            return
        try:
            preview = self.call(*args,"--",question or "")
        except Blocked:
            say("Wähle einen belegten Platz und bis zu fünf verschiedene offene Punkte. Mit !glad waiting prüfen.")
            return
        profile = self.seated(self.launched(view),view)["pair"][addressing.SEATS.index(seat)]
        lines = [f"**Eine Antwort von {seat.upper()} · {profile}** · Nur die Aussagen, keine Git-Kopie.",
                 addressing.secret_notice(preview)]
        for item in preview["points"]:
            lines.append(f"P{item['number']} · {item['question']}\n{item['excerpt']}")
            if item.get("opposing"):
                lines.append("Gegenposition: "+item["opposing"])
        lines.append(f"Die Punkte bleiben offen. Zur Freigabe innerhalb von zehn Minuten denselben Befehl mit dem Zusatz jetzt {preview['approve']} senden.")
        for key, part in self.parts("ask-"+msg, addressing.safe("\n\n".join(lines))):
            self.checked(root,msg,signature(post))
            self.send(root,key,part)

    def point_guard(self,root,room,point):
        guard = self.one(
            "SELECT guard FROM shown_points WHERE root=? AND room=? AND num=? AND version=?",
            root, room, int(point[1]), int(point[2] or 1))
        if not guard:
            raise Blocked("No matching displayed point")
        return guard

    def recheck(self, p, root, msg, room, profiles, text, busy, say):
        """Check one claim again after a changed question, criterion or material.
        Preview first; an unchanged claim starts no model."""
        m = re.fullmatch(r"[pP]([1-9]\d{0,5})\s+(?:((?:frisch )?[a-hA-H])\s+)?(frage|kriterium|material|commit)\s+(.+?)(?:\s+jetzt\s+([0-9a-f]{10}))?",
                         text.strip(), re.S)
        if not m:
            say("Beispiel `!glad recheck P2 kriterium Windows`. Ebenso mit `frage`, `material` "
                "oder `commit SHA` im Projektgespräch. "
                "`P2 B` fragt Platz B, `P2 frisch B` einen frischen Client mit dem Profil von B.")
            return
        number, target, field, value, code = m.groups()
        value = value.strip()
        if field == "commit":
            # Only the released project of this conversation, at a commit it holds.
            project = self.projects.get((self.call("show",room)["launch"].get("project") or {}).get("name"))
            if not project or not re.fullmatch(r"[0-9a-f]{7,64}", value):
                say("Commit nur im Projekt-Review und als Hex-SHA, etwa `!glad recheck P2 commit 1a2b3c4`.")
                return
            cmd = ["recheck", room, number, "--repo", project["path"], "--revision", value]
        else:
            flag = {"frage": "--question", "kriterium": "--criterion", "material": "--material"}[field]
            cmd = ["recheck", room, number, flag, value]
        if target:
            seat = target[-1].lower()
            index = addressing.SEATS.index(seat)
            if index >= len(profiles):
                say("Diesen Platz gibt es hier nicht.")
                return
            cmd += ["--independent", "--client", profiles[index]] if target.startswith("frisch ") else ["--seat", seat]
        try:
            preview = self.call(*cmd)
            if "--client" in cmd:
                profile = cmd[-1]
            elif preview["turns"]:
                profile = profiles[addressing.SEATS.index(preview["reviewer"])]
                cmd += ["--client", profile]
                preview = self.call(*cmd)
        except Blocked as error:
            if "Choose who checks" in (getattr(error, "detail", "") or ""):
                say(f"Wer soll P{number} prüfen? `!glad recheck P{number} B {field} …` fragt Platz B, "
                    f"`P{number} frisch B` einen frischen Client mit dem Profil von B.")
                return
            say(addressing.safe("Keine erneute Prüfung: " + (getattr(error, "detail", "") or "Punkt und Gesprächsstand prüfen.")[:300]))
            return
        if not preview["turns"]:
            say(f"P{number} · Frage, Kriterium und Material unverändert. Kein Modellstart.")
            return
        reviewer = "einen frischen Client" if preview.get("independent") else preview["reviewer"].upper()
        if code != preview["approve"][:10]:
            labels = {"question": "Frage", "criterion": "Kriterium", "material": "Material", "commit": "Commit"}
            lines = [addressing.secret_notice(preview) + f"**P{number} erneut prüfen?** Aussage: {(preview.get('excerpt') or '')[:300]}"]
            if preview.get("repeat_turn"):
                lines.append(f"Seit Antwort {preview['repeat_turn']} hat sich nichts geändert.")
            if preview.get("against"):
                lines.append("Gegenposition: "+preview["against"]["excerpt"][:300])
            if preview["proposed"].get("commit") and "commit" not in preview["changed"]:
                lines.append("Commit · " + preview["proposed"]["commit"])
            lines.append(f"Frischer Client · {profile}")
            lines += [f"- {labels[k]}: {preview['previous'].get(k) or '—'} → {preview['proposed'].get(k) or '—'}"
                      for k in preview["changed"]]
            lines.append(f"Prüft nur {reviewer} · {preview['turns']} neuer Auftrag · übrig {preview['remaining']}. "
                         f"Das bisherige Urteil v{preview['previous_version']} ({preview['previous_status']}) bleibt im Verlauf.")
            if code:
                lines.append("Stand hat sich seit der Vorschau geändert.")
            who = target + " " if target else ""
            if preview.get("secrets", {}).get("count"):
                lines.append(f"Zum Senden denselben Befehl mit dem Zusatz ` jetzt {preview['approve'][:10]}` wiederholen.")
            else:
                lines.append(f"Senden mit `!glad recheck P{number} {who}{field} {value} jetzt {preview['approve'][:10]}`.")
            say(addressing.safe("\n".join(lines)))
            return
        if busy:
            say("Die Runde läuft. Danach erneut senden.")
            return
        self.checked(root, msg, signature(p))
        try:
            if preview.get("repeat_turn"):
                cmd.append("--again")
            sent = self.call("--send-id", "mm-" + msg, *cmd, "--approve", preview["approve"])
        except Blocked as error:
            say(addressing.safe("Nicht gestartet: " + (getattr(error, "detail", "") or "lokalen Stand prüfen.")[:300]))
            return
        self.started(p, root, sent, 1, say)

    def follow(self, p, root, msg, view, op, text, busy, say):
        """`!glad adopt` starts the conversation Forseti planned, `!glad clarify` answers
        its one question. The engine holds thought, plan and recipients."""
        if op == "clarify" and (not text.strip() or len(text.encode()) > 8192):
            say("Antwort fehlt. Beispiel `!glad clarify Für das Homelab`.")
            return
        if busy:
            # Finished in the engine, but the thread has not shown the plan yet.
            say(f"Forseti antwortet noch. Danach erneut `!glad {op}`.")
            return
        names = [n.strip() for n in text.split("|")] if text.strip() else []
        self.checked(root, msg, signature(p))
        args = ["--send-id", "mm-" + msg, *(["--channel-origin", self.scope] if self.desktop else [])]
        args += (["follow-plan", view["id"], "--", *names] if op == "adopt" else
                 ["answer-forseti", view["id"], "--", text.strip()])
        try:
            opened = self.call(*args)
        except Blocked as error:
            say(addressing.safe("Kein Start: " + (getattr(error, "detail", "") or "lokalen Stand prüfen.")[:300]))
            return
        why = opened.get("refused")
        if why:
            say(addressing.safe({
                "no_advice": "Nur im Forseti-Thread mit bekannten Empfängern. Neue Nachricht: `!glad advice A Ziel | Frage`. Nichts gestartet.",
                "busy": f"Forseti antwortet noch. Danach erneut `!glad {op}`.",
                "clarify": "Forseti fragt zuerst: " + opened.get("question","") + "\nAntworten mit `!glad clarify Antwort`. "
                           "Oder Rollen selbst wählen mit `!glad adopt Rolle | Rolle`.",
                "no_question": "Hier ist keine Rückfrage offen. `!glad adopt` übernimmt einen Plan, "
                               "`!glad adopt Rolle | Rolle` startet mit eigenen Rollen.",
                "roles": "Kein übernehmbarer Vorschlag. Rollen selbst wählen mit `!glad adopt Rolle | Rolle`, "
                         "etwa " + ", ".join(opened.get("known",[])) + ". Ohne Forseti: `!glad chat Frage`.",
                "followed": f"{' / '.join(opened.get('roles',[]))} wurde hier schon übernommen. Das Gespräch steht im Verlauf "
                            "(gladsheim list). Andere Rollen mit `!glad adopt Rolle | Rolle`.",
            }[why]))
            return
        self.bind(root, opened["id"], signature(p), True, aside=op == "clarify")
        self.started(p, root, opened, len(opened["launch"]["pair"]), say)

    def forseti_note(self, room, job):
        """What the owner can do with Forseti's reply. The engine reads it; nothing here sends or decides."""
        if job.get("forseti") == "opening":
            kind = self.call("forseti", room)["kind"]
            return "\n\n" + dict(
                plan="Plan, nichts gestartet. Übernehmen mit `!glad adopt`, eigene Rollen mit `!glad adopt Rolle | Rolle`.",
                clarify="Rückfrage. Nur die Antwort senden: `!glad clarify Antwort`.").get(
                kind, "Kein übernehmbarer Plan. Rollen selbst wählen mit `!glad adopt Rolle | Rolle` oder ohne Forseti `!glad chat Frage`.")
        if job.get("forseti") == "moderation":
            read = self.call("forseti", room, "--job", job["job"])
            kind = read.get("next", {}).get("kind")
            return "\n\n" + dict(
                question="Vorschlag für die nächste Runde, nicht gesendet. Übernehmen mit `!glad next` und der Frage.",
                proposal="Beschlussentwurf, nichts beschlossen. Du entscheidest mit `!glad decide Beschluss | Beleg`.").get(
                kind, "Zusammenfassung nicht auswertbar, nichts gesendet oder beschlossen. Selbst weiter mit `!glad next Frage`.")
        return ""

    def guide_step(self, room, view, profiles, text, say):
        """A checked guide from the host: show the path with reasons and consequences,
        let the owner settle ties, then send only the next open question."""
        m = re.fullmatch(r"(.+?)((?:\s+\d{1,2}=\d{1,2})*)(?:\s+jetzt\s+([0-9a-f]{10}))?", text.strip())
        if not m:
            say("Beispiel `!glad guide Vorlage`. Gleichstand mit `!glad guide Vorlage 2=3` auflösen.")
            return None
        name, picks, code = m[1], m[2].split(), m[3]
        try:
            plan = self.call("rounds", room, "--template", name,
                             *[a for c in picks for a in ("--choose", c)],
                             *[a for pr in profiles for a in ("--participant", pr)])
        except Blocked as error:
            say(addressing.safe("Vorlage jetzt nicht anwendbar: " + (getattr(error, "detail", "") or "Vorlage und Rundenstand prüfen.")[:300]
                                + "\nNichts gesendet."))
            return None
        again = f"!glad guide {name}" + "".join(" " + c for c in picks)
        if "choices" in plan:
            lines = [f"**Q{plan['step']} · {plan['question']}**",
                     "Mehrere Wege mit gleicher Priorität. Die Wahl liegt bei dir:"]
            lines += [f"- `{plan['step']}={c['next']}` · Anlass: {c['reason']} · Folge: {c['consequence']}" for c in plan["choices"]]
            lines.append(f"Wählen mit `{again} {plan['step']}=ZIEL`. Nichts gesendet.")
            say(addressing.safe("\n".join(lines)))
            return None
        if plan.get("status") == "already discussed":
            say("Alle Fragen dieser Vorlage sind bereits besprochen. Nichts gesendet.")
            return None
        if code != plan["approve"][:10]:
            lines = [f"**Vorlage {name}** · bis zu {plan['max_turns']} Antworten"]
            for step in plan["path"]:
                c = step["choice"]
                lines.append(f"- Q{step['step']} · Anlass: {c['reason']} · Folge: {c['consequence']}"
                             + (" · bereits besprochen, wird übersprungen" if step["already_discussed"] else ""))
            lines.append(f"Als Nächstes gefragt: {plan['questions'][0]}")
            if code:
                lines.append("Pfad oder Gesprächsstand hat sich seit der Vorschau geändert.")
            lines.append(f"Senden mit `{again} jetzt {plan['approve'][:10]}`. Danach erneut `{again}` für die nächste Frage.")
            say(addressing.safe("\n".join(lines)))
            return None
        return plan["questions"][0], plan["guard"], f"{name}={plan['guide_sha256']}"

    def point_card(self,root,room,msg,stamp,*,stale=False,prefix=""):
        waiting = self.call("waiting",room)
        items = waiting["items"]
        coverage = "\n".join(f"Antwort {item['turn']} · " + addressing.safe(addressing.coverage_text(item))
                             for item in waiting.get("coverage", []))
        for key, part in self.parts(f"coverage-{msg}", coverage):
            self.checked(root,msg,stamp)
            self.send(root, key, part)
        self.db.execute("DELETE FROM shown_points WHERE root=? AND room=?", (root,room))
        note = "Kein Eintrag. Bitte den aktuellen Stand prüfen.\n" if stale else prefix
        if not items:
            self.checked(root,msg,stamp)
            self.send(root,"points-"+msg,note+"Keine offenen Punkte in diesem Gespräch.")
            return
        if items[0].get("kind") == "reveal":
            self.checked(root,msg,stamp)
            self.send(root, "points-"+msg, note + "Bewertung abgeschlossen · "
                      + since(items[0]["age"]) + " · Mit `!glad reveal` gemeinsam aufdecken.")
            return
        if any(item.get("number") for item in items):
            note += ("Belege mit !glad why prüfen. Optionen: !glad confirm (Aussage gilt, Punkt geschlossen), "
                     "!glad reject (Aussage verworfen, Punkt geschlossen), !glad defer (bleibt offen mit Grund, später erneut), !glad fixed (an einem neueren Commit behoben).")
        labels = {"criterion":"Kriterium","material":"Material","question":"Frage","commit":"Git-Stand"}
        for start in range(0,len(items),16):
            rows = items[start:start+16]
            lines = [note] if note else []
            shown = []
            for item in rows:
                if item.get("kind") == "decision":
                    lines.append("Beschluss" + revisit_label(item) + " · `!glad why` · `!glad weiter Frage` · `!glad revisit Datum` oder `!glad revisit ohne`")
                    continue
                age = since(item.get("age",0))
                if item.get("kind") == "assignment":
                    step = assignment.next_step({"state":"complete"}) if item["status"]=="complete" else "`!glad work`"
                    lines.append(f"Auftrag · {ORDER.get(item['status'],item['status'])} · {age} · {step}")
                    continue
                if item.get("kind") == "forseti":
                    lines.append(f"Forseti · {age} · `!glad step` · " + addressing.safe(item["question"])[:200])
                    continue
                n,v = item["number"],item["version"]
                ref = f"P{n}" if v == 1 else f"P{n}v{v}"
                state = "vertagt" if item["status"]=="deferred" else "offen"
                changed = ", ".join(labels.get(x,"Grundlage") for x in item.get("changes",[]))
                line = f"{ref} · {state} · {age}" + revisit_label(item)
                if item.get("place_note"):
                    line += " · " + addressing.safe(place_note(item["place_note"]))
                if item.get("withdrawn"):
                    line += " · Prüfung zurückgezogen"
                if item.get("question"):
                    line += " · " + point_question(item)[:200]
                if item.get("with","me") != "me":
                    line += " · liegt bei " + ("Betrieb" if item["with"]=="operator" else "Umsetzung")
                if changed:
                    line += " · geändert: "+changed
                if item["ready"]:
                    shown.append((root,room,n,v,item["guard"]))
                    if len(shown)==1:
                        lines.append(f"Beispiel: !glad defer {ref} | Grund")
                else:
                    line += " · noch nicht entscheidbar"
                lines.append(line)
            for key, part in self.parts(f"points-{msg}-{start}", "\n".join(lines)):
                self.checked(root,msg,stamp)
                self.send(root, key, part)
            self.db.executemany("INSERT INTO shown_points VALUES(?,?,?,?,?)",shown)

    def change_group(self, p, root, room, text, say):
        match = re.fullmatch(r"(.+?)(?: jetzt ([0-9a-f]{10}))?", text)
        if not match:
            say("Mit `!glad wechsel NAME` eine Gruppe aus `!glad groups` wählen.")
            return
        name, code = match.groups()
        args = ["--send-id", "mm-"+p["id"], *(["--channel-origin", self.scope] if self.desktop else []),
                "change-group", room, "--thread", self.thread(root)]
        if code:
            args += ["--approve", code]
        self.checked(root, p["id"], signature(p))
        try:
            result = self.call(*args, "--", name)
        except Blocked:
            say("Wechsel nicht bestätigt. Stand mit `!glad status` prüfen und die Gruppe mit `!glad groups` wählen.")
            return
        if code:
            self.bind(root, result["id"], signature(p), True)
            self.started(p, root, result, len(result["launch"]["pair"]), say)
            return
        group = result["group"]
        people = ", ".join(f"{role} ({group['profiles'][seat]})"
                           for seat, role in zip(addressing.SEATS, addressing.names(group)))
        body, refusal = sources.shown(
            addressing.secret_notice(result) + "**Gruppe wechseln** · Vorschau",
            f"Frage\n{result['question']}\n\nVerlauf\n{result['history']}",
            addressing.safe(f"Empfänger: {people}. Bis zu {result['turns']} Antworten in {result['hours']} Stunden.\n"
                            "Die neue Gruppe beginnt hier im Thread mit der Frage und dem Verlauf oben. "
                            "Der bisherige Raum bleibt erhalten. Dateien und Sitzungen bleiben dort.\n"
                            f"Innerhalb von 10 Minuten starten mit `!glad wechsel {name} jetzt {result['code']}`."),
            "gladsheim room")
        say(refusal or body)

    def partial_reveal(self, p, root, view, text, say):
        if not view["can"].get("partial"):
            say("Dafür muss eine Antwort vorliegen und mindestens eine weitere noch ausstehen. "
                "Laufende Anfragen müssen zuerst enden.")
            return
        scope = "partial:"+self.thread(root)
        binding = digest([view["id"], [(j["job"], j["state"], j.get("omission")) for j in view["jobs"]]])
        if text == "teil":
            code = self.approvals.grant(scope, binding, replace=True)
            say("Noch nichts aufgedeckt. Fehlende Antworten werden endgültig ausgelassen. "
                f"Zum Aufdecken innerhalb von 10 Minuten bestätigen mit `!glad reveal teil jetzt {code}`.")
            return
        confirm = re.fullmatch(r"teil jetzt ([0-9a-f]{10})", text)
        if not confirm:
            say("Für eine Vorschau `!glad reveal teil` senden. Noch nichts aufgedeckt.")
            return
        self.checked(root, p["id"], signature(p))
        try:
            self.approvals.redeem(confirm[1], scope, binding)
            revealed = self.call("reveal-partial", view["id"])
        except Blocked:
            say("Aufdecken nicht bestätigt. Stand mit `!glad status` prüfen.")
            return
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            self.db.execute("DELETE FROM pending WHERE root=? AND stage='blind'", (root,))
            self.track(p, root, [j for j in revealed["jobs"] if not j.get("omission")], "publish")
        say("Vorliegende Antworten aufgedeckt. Fehlende Antworten wurden ausgelassen.")

    def room_report(self, root, msg, stamp, view, op, text, say):
        room = view["id"]
        if text and op != "adr" and (op != "export" or text != "lesbar"):
            say("Ungültige Eingabe. Beispiele mit `!glad help all` anzeigen.")
            return
        if view["phase"] not in ("open", "superseded", "decided"):
            say("Kein öffentlicher Verlauf. Verdeckte Antworten bleiben privat.")
            return
        read = None
        try:
            if op == "export":
                if not text and any(j.get("shared") is False for j in view["jobs"]):
                    say("Das Protokoll enthält private Beiträge. Bitte `!glad export lesbar` verwenden.")
                    return
                report = self.call("reading-copy" if text else "export", room)
            elif op == "adr":
                points = text.upper().split()
                if not all(re.fullmatch(r"P[1-9][0-9]{0,5}", point) for point in points):
                    say("Punkte wie in `!glad adr P1 P2` angeben.")
                    return
                report = self.call("adr", room, *[a for point in points for a in ("--point", point[1:])])
            elif op == "vergleich":
                report = self.call("compare", room)
            elif op == "highlights":
                lines = []
                for i, label, body in self.call("highlights", room):
                    kind, sep, seats = label.partition(" · ")
                    title = HIGHLIGHTS.get(kind, kind) + sep + seats
                    if i < len(view["jobs"]):
                        lines.append(f"**{title} · Antwort {i+1} · {addressing.name(view['jobs'][i])}**\n{body}")
                report = "\n\n".join(lines) or "Noch keine hervorgehobenen Beiträge."
            else:
                recent = self.call("catch-up", room) if op == "neu" else view
                lines = []
                for point in recent.get("points", []):
                    date = revisit_label((point.get("decisions") or [{}])[-1])
                    label = f"P{point['number']} · {POINT_STATUS.get(point['status'], 'offen')}{date} · {point_question(point)}"
                    note = "\n" + place_note(point["place_note"]) if point.get("place_note") else ""
                    for link in point.get("replies", []):
                        part = f"Absatz {link['paragraph']}" if link.get("paragraph") else "gesamte Antwort"
                        note += f"\nAntwort {link['turn']} · {part}"
                    lines.append(f"{label}\n{point['excerpt']}{note}")
                shared = {j["job"] for j in view["jobs"] if j.get("shared")}
                # Stop before a private answer. It stays unread in the terminal.
                for job in itertools.takewhile(lambda j: j["job"] in shared, recent.get("new", [])):
                    read = job["job"]
                for job in recent.get("new", []):
                    if job["job"] in shared:
                        author = job["author"].replace("Independent reviewer", "Unabhängige Prüfung")
                        lines.append(f"{author} · {job['question']}\n{job['answer']}")
                report = "\n\n".join(lines) or ("Keine neuen Antworten oder offenen Punkte." if op == "neu" else "Keine Punkte.")
        except Blocked:
            say({"export": "Für den Export fehlt ein Beschluss.",
                 "adr": "Kein Entwurf. Die Auswahl mit `!glad punkte` prüfen.",
                 "vergleich": "Kein Vergleich mit einem früheren Stand verfügbar."}.get(op, "Verlauf derzeit nicht verfügbar."))
            return
        if op in ("export", "adr") and isinstance(report, dict):
            report = addressing.secret_notice(report) + german_record(report["text"])
        elif op in ("export", "adr", "vergleich"):
            report = german_record(report)
        self.post_record(root, msg, stamp, addressing.safe(report))
        if read:
            self.call("catch-up", room, "--through", read)

    def post_record(self, root, msg, stamp, report):
        for key, part in self.parts(f"evidence-{msg}", report):
            self.checked(root,msg,stamp)
            self.send(root, key, part)

    def finding(self, op, text, view, root, msg, stamp, busy, say):
        room = view["id"]
        if view["phase"] == "blind":
            say("Noch keine öffentliche Diskussion. Verdeckte Antworten bleiben privat.")
            return
        if op != "why":
            if busy or view["can"]["record"] != "ok":
                say("Kein Eintrag. Bitte den laufenden oder abgeschlossenen Stand mit !glad status prüfen.")
                return
            fields = [word.strip() for word in text.split("|")]
            if (len(fields) not in (2,3) and not (op=="decide" and len(fields) in (4,5))) or not all(fields) or len(text.encode())>8192:
                say("Eintrag fehlt. Nutze `!glad decide Beschluss | Beleg | offener Einwand` "
                    "oder `!glad defer P1 | Grund | Einwand`. Der dritte Teil ist optional.")
                return
            subject, evidence = fields[:2]
            extra = ["--objection="+fields[2]] if len(fields)>=3 else []
            if op in ("decide", "defer"):
                # A decision may say "bis Freitag" itself. Only a date makes it a reminder.
                date = r"\S+" if op == "defer" else r"\d+[.-]\d+[.-]\d+"
                match = re.fullmatch(rf"(.+?)\s+bis\s+({date})", subject, re.I | re.S)
                if match:
                    subject = match[1].strip()
                    extra.append("--revisit=" + iso_day(match[2]))
                elif op == "defer" and subject.lower().endswith(" bis"):
                    say(DATE_HINT)
                    return
            if op == "decide":
                if len(fields)>=4:
                    extra.append("--acceptance="+fields[3])
                if len(fields)==5:
                    extra.append("--scope="+fields[4])
                action = ["decide",room,*extra,"--via=mattermost","--",subject,evidence]
            else:
                point = re.fullmatch(r"[pP]?([1-9][0-9]{0,5})(?:v([1-9][0-9]{0,5}))?",subject)
                if not point:
                    say("Bitte eine Punktnummer angeben, zum Beispiel P1.")
                    return
                verdict = {"defer":"deferred","confirm":"confirmed","reject":"rejected","fixed":"fixed"}[op]
                try:
                    guard = self.point_guard(root,room,point)
                except Blocked:
                    self.point_card(root,room,msg,stamp,stale=True)
                    return
                action = ["resolve",room,*extra,"--guard",guard,"--",point[1],verdict,evidence]
            self.checked(root,msg,stamp)
            try:
                self.call(*action)
            except Blocked as error:
                if "Choose today or a later date" in getattr(error,"detail",""):
                    say(DATE_HINT)
                    return
                if op != "decide":
                    self.point_card(root,room,msg,stamp,stale=True)
                    return
                say(addressing.safe("Eintrag nicht bestätigt: "
                    + (getattr(error, "detail", "") or "Stand mit !glad why prüfen.")[:300]
                    + "\nPunkte als Quelle in eckigen Klammern nennen, etwa [P2]."))
                return
        if op == "defer":
            self.point_card(root,room,msg,stamp)
        report = addressing.safe(self.call("why",room))
        for p in view.get("points",[]):
            if p.get("missing_source"):
                report=report.replace("Not checkable · missing "+p["missing_source"],point_question(p))
        report = report.replace("\nAccepted commit ", "\nAbgenommener Commit ").replace("\nAcceptance reason\n","\nAbnahmegrund\n")
        for turn, job in enumerate(view["jobs"], 1):
            if job.get("coverage_text"):
                original = f"Coverage · Turn {turn}\n    " + job["coverage_text"].replace("\n", "\n    ")
                translated = f"Prüfumfang · Antwort {turn}\n    " + addressing.coverage_text(job).replace("\n", "\n    ")
                report = report.replace(addressing.safe(original), addressing.safe(translated))
        report = re.sub(r"(?m)^Opposing statement · (\S+) · paragraph (\d+)$", r"Gegenposition · \1 · Absatz \2", report)
        report = re.sub(r"(?m)^Owner addition · Turn (\d+) · ([A-H]) · (waiting|taken in|too late)$",
                        lambda m: f"Ergänzung · Antwort {m[1]} · {m[2]} · {ADDITION[m[3]]}", report)
        report = re.sub(r"(?m)^Revisit (\d{4}-\d{2}-\d{2})$", r"Wiedervorlage am \1", report)
        if op != "why":
            report = "Gespeichert. Verlauf mit `!glad why` anzeigen.\n\n"+report
        self.post_record(root, msg, stamp, report)

    def write_catalog(self):
        if getattr(self, "desktop_home", None) and getattr(self, "catalog_config", None):
            write_catalog(self.desktop_home, self, self.catalog_config)

    def hand_over(self):
        """Once after an update: rooms opened by an older bridge keep their recipients,
        limits and project. The engine takes the record over and never replaces its own."""
        if not self.one("SELECT 1 FROM sqlite_master WHERE name='choices'"):
            return
        # Fails while the engine is away or older. Then nothing is marked as done.
        ready = lambda: self.call("choose-lineup", "--", "-")
        ready()
        named = {}
        if self.one("SELECT 1 FROM sqlite_master WHERE name='project_chats'"):
            named = {r: dict(name=n, revision=v) for r, n, v in self.db.execute("SELECT room,name,revision FROM project_chats")}
        for room, settings in self.db.execute("SELECT room,settings FROM choices").fetchall():
            old = json.loads(settings)
            label = dict(source=str(old.get("source") or "Raum"))
            shown = re.match(r"([\w.-]+) · ([0-9a-f]{8,64})\b", old.get("checkout") or "")
            if room in named or shown:
                label["project"] = named.get(room) or dict(name=shown[1], revision=shown[2])
            # A plan already followed once stays closed: its roles were only known here.
            if old.get("advice_base") and not old.get("adopted"):
                label["advice"] = old["advice_base"]
            try:
                self.call("keep-launch", room, json.dumps(dict(
                    pair=old["pair"], turns=old["turns"], hours=old["hours"], label=label)))
            except (Blocked, KeyError):
                ready()
                print("Kept no recipients for one older room. It uses its last clients.", file=sys.stderr)
        self.db.execute("DROP TABLE IF EXISTS choices_taken")
        self.db.execute("ALTER TABLE choices RENAME TO choices_taken")

    def tick(self):
        sources.poll(self)
        if time.time() - self.sources_checked > 30:
            self.sources_checked = time.time()
            sources.refresh(self)
        self.hand_over()
        before = self.one("SELECT ts FROM cursor")
        waiting = {msg:(created, stamp) for msg, created, stamp in
                   self.db.execute("SELECT id,created,stamp FROM received ORDER BY created,id")}
        posts = ((p["id"], p) for p in self.channel.recent(before)
                 if p["create_at"] >= before and p["id"] not in waiting)
        retries = ((msg, None) for msg in waiting)
        for msg, p in itertools.chain(retries, posts):
            try:
                if p is None:
                    created, stamp = waiting[msg]
                    if not -30000 <= now()-created <= 120000:
                        self.handled(msg)
                        continue
                    p = self.channel.get(msg)
                    if signature(p) != stamp:
                        raise InvalidPost("Changed source")
                self.incoming(p)
            except InvalidPost:
                self.handled(msg)
            except (Blocked, OSError, ValueError) as error:
                if p and "room was deleted" in getattr(error, "detail", ""):
                    # A late reply neither revives the room nor moves to another one.
                    msg = identifier(p["id"])
                    root = identifier(p.get("root_id") or msg)
                    self.db.execute("DELETE FROM room_status WHERE root=?", (root,))
                    self.send(root, "notice-"+msg,
                              "Dieser Raum wurde gelöscht. Deine Nachricht wurde nicht gesendet.")
                else:
                    print("Command blocked. Check source, audience and engine.", file=sys.stderr)
            if msg not in waiting and p["create_at"] > before:
                before = p["create_at"]
                self.db.execute("UPDATE cursor SET ts=?", (before,))
        try:
            self.channel.check()
        except Blocked:
            return
        self.export_desktop()
        projects.reactions(self,signature)
        sources.reactions(self)
        assignment.reactions(self,signature)
        assignment.refresh(self)
        if self.desktop:
            self.link_desktop()
        self.publish_desktop()
        # A turn started at the terminal may have no round card in this thread.
        for msg, (room, root, stamp, selected) in list(self.addition_posts.items()):
            try:
                if self.one("SELECT room FROM active_threads WHERE root=?", root) != room:
                    raise InvalidPost("Room changed")
                jobs = self.call("show", room)["jobs"]
                body = additions(jobs, selected)
                if body:
                    self.update(msg, root, stamp, body, set())
                if any(a["seq"] in selected and a["state"] == "waiting"
                       for j in jobs for a in j.get("additions", [])):
                    continue
            except (Blocked, OSError, ValueError, subprocess.SubprocessError):
                print("Addition status unavailable. Check the room.", file=sys.stderr)
            del self.addition_posts[msg]
            self.last.pop(msg, None)
        for args in self.db.execute("SELECT * FROM pending").fetchall():
            try:
                self.deliver(*args)
            except (Blocked, OSError):
                print("Delivery held. Check source, audience and local state.", file=sys.stderr)
        for key, root, msg, stamp, body, tries in self.db.execute("SELECT * FROM notices").fetchall():
            try:
                self.checked(root, msg, stamp)
                self.send(root, key, body)
            except InvalidPost:
                pass
            except (Blocked, OSError, ValueError):
                print("Round notice unconfirmed. Check the thread.", file=sys.stderr)
                # About a minute. `!glad status` shows the round without the notice.
                if tries < 20:
                    self.db.execute("UPDATE notices SET tries=tries+1 WHERE id=?", (key,))
                    continue
            self.db.execute("DELETE FROM notices WHERE id=?", (key,))
        try:
            self.board()
        except (Blocked, OSError, ValueError, subprocess.SubprocessError):
            print("Overview update held.", file=sys.stderr)
        # Also after a restart, and once participants have answered each other.
        for (room,) in self.db.execute("""SELECT room FROM queued WHERE room NOT IN
                (SELECT room FROM active_threads JOIN pending USING(root))""").fetchall():
            try:
                self.advance(room)
            except Blocked as error:
                if "room was deleted" in getattr(error, "detail", ""):
                    self.db.execute("DELETE FROM queued WHERE room=?", (room,))


def catalog_pins(projects):
    return {name:{k:p[k] for k in ("path","revision","github_snapshot","reserve_mib") if k in p}
            for name,p in projects.items()}


def write_catalog(home,bridge,config):
    """Expose only selectable pins and the checked destination to this engine's owner."""
    pins=catalog_pins(bridge.projects)
    bridge.desktop_home=home
    bridge.catalog_config=config
    bridge.desktop_name=getattr(getattr(bridge,"channel",None),"name",config["channel"])
    bridge.destination=config["url"].rstrip("/")+" / #"+bridge.desktop_name
    data=dict(projects=pins,scope=bridge.scope,channel=config["channel"],destination=bridge.destination,
              interactive=getattr(bridge,"desktop",False) and bridge.conversation)
    with tempfile.NamedTemporaryFile(mode="w",dir=home,delete=False) as out:
        json.dump(data,out)
    os.replace(out.name,home/"mattermost.json")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("config", type=Path)
    parser.add_argument("state", type=Path)
    parser.add_argument("credential", type=Path)
    parser.add_argument("--follow", metavar="REVIEW", help="Preview a private one-day status feed")
    parser.add_argument("--with-reply", action="store_true", help="Also offer the latest published reply")
    args = parser.parse_args()
    if args.with_reply and not args.follow:
        parser.error("--with-reply needs --follow")
    os.umask(0o077)
    config = json.loads(args.config.read_text())
    channel = Channel(config, args.credential)
    bridge = Bridge(channel, config, args.state)
    # Poll for reader approval after a membership change. A feed still needs approval.
    channel.check(None if args.follow else channel.members())
    if args.follow:
        code, summary, preview = bridge.offer(args.follow,args.with_reply)
        print("Read-only for 24 hours · private channel",channel.channel)
        print(summary)
        if preview:
            print("Optional reply available with !glad read")
            print("".join(c if c.isprintable() or c=="\n" else "?" for c in preview))
        print("To share, post in this private channel within ten minutes")
        print("!glad watch",code)
        return
    if os.environ.get("GLADSHEIM_HOME"):
        write_catalog(Path(os.environ["GLADSHEIM_HOME"]),bridge,config)
    print("Private channel connected", flush=True)
    while True:
        try:
            bridge.tick()
        except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
            print("Check bridge and engine status:", type(error).__name__, file=sys.stderr)
            time.sleep(10)
        time.sleep(3)


if __name__ == "__main__":
    main()
