"""Small HTTPS transport for one private Mattermost channel."""
import http.client
import json
from pathlib import Path
import re
import ssl
import time
from urllib.parse import urlsplit


from texts import t


class Blocked(Exception):
    """The configured audience or the identity cannot be verified."""


def transient(error):
    return (isinstance(error, OSError) or str(error) == "Mattermost response interrupted"
            or re.fullmatch(r"Mattermost HTTP (408|429|5\d\d)", str(error)) is not None)


def unposted(error):
    """Mattermost read nothing of the request, so nothing was posted."""
    return str(error) == "Mattermost HTTP 429"


class InvalidPost(Blocked):
    """The source was changed or removed."""


class Uncertain(Blocked):
    """A search did not find the post of an attempt without a receipt."""


def identifier(value):
    if not isinstance(value, str) or not re.fullmatch("[a-z0-9]{26}", value):
        raise Blocked("Invalid Mattermost id")
    return value


class Channel:
    def connect(self, origin, credential):
        url = urlsplit(origin)
        if (url.scheme != "https" or not url.hostname or url.username is not None
                or url.path not in ("", "/") or url.query or url.fragment):
            raise Blocked("Expected an HTTPS origin in url, without a path")
        self.host = url.hostname
        self.port = url.port or 443
        self.connection = http.client.HTTPSConnection(self.host, self.port, timeout=12,
                                                      context=ssl.create_default_context())
        self.token = Path(credential).read_text().strip()
        if not self.token:
            raise Blocked("The file with the access token is empty")

    def __init__(self, config, credential):
        self.connect(config["url"], credential)
        for name in ("team", "channel", "owner", "bot"):
            try:
                setattr(self, name, identifier(config[name]))
            except Blocked as error:
                raise Blocked(f"{error} in {name}. Use the 26 characters of the ID, not the name") from None
        if self.owner == self.bot:
            raise Blocked("Missing service identity")
        self.desktop_origin = None
        self.route = f"/channels/{self.channel}"

    def api(self, path, body=None, *, method=None, byte_limit=None):
        conn = self.connection
        try:
            headers = {"Authorization": "Bearer " + self.token, "Content-Type": "application/json"}
            conn.request(method or ("GET" if body is None else "POST"), "/api/v4" + path,
                         None if body is None else json.dumps(body).encode(), headers)
            response = conn.getresponse()
            if response.status == 404 and re.fullmatch(r"/posts/[a-z0-9]{26}", path):
                raise InvalidPost("Post removed")
            if response.status not in (200, 201):
                raise Blocked(f"Mattermost HTTP {response.status}")
            if byte_limit is not None:
                raw = response.read(byte_limit + 1)
                if isinstance(response.length, int) and response.length > 0 and len(raw) <= byte_limit:
                    raise Blocked("Incomplete file")
                if len(raw) > byte_limit:
                    raise OverflowError
                return raw
            raw = response.read(4*1024*1024 + 1)
            if len(raw) > 4*1024*1024:
                raise Blocked("Response too large")
            if isinstance(response.length, int) and response.length > 0:
                raise Blocked("Mattermost response interrupted")
            return json.loads(raw)
        except http.client.HTTPException as error:
            conn.close()
            raise Blocked("Mattermost response interrupted") from error
        except Exception:
            conn.close()
            raise

    # Further members the owner accepted with `!glad readers`. They read; only
    # the owner's posts and reactions count. The bridge loads them from its database.
    readers = frozenset()

    def members(self):
        # ponytail: one page; a channel with 200 or more members is refused.
        found = self.api(self.route + "/members?per_page=200")
        ids = {m["user_id"] for m in found}
        if len(found) >= 200 or not {self.owner, self.bot} <= ids:
            raise Blocked("Channel or audience changed")
        return ids - {self.owner, self.bot}

    def check(self, readers=None):
        account = self.api("/users/me")
        room = self.api(self.route)
        if (account.get("id") != self.bot or account.get("delete_at") != 0
                or room.get("id") != self.channel or room.get("team_id") != self.team
                or room.get("type") != "P" or room.get("delete_at") != 0
                or self.members() != (self.readers if readers is None else readers)):
            raise Blocked("Channel or audience changed")
        self.name = room.get("name") or self.channel

    def permalink(self, root):
        team = self.api("/teams/"+self.team)
        name = team.get("name")
        if (team.get("id") != self.team or not isinstance(name,str)
                or not re.fullmatch(r"[a-z0-9_-]+",name)):
            raise Blocked("Cannot verify team link")
        host = f"[{self.host}]" if ":" in self.host else self.host
        origin = host if self.port == 443 else f"{host}:{self.port}"
        return f"https://{origin}/{name}/pl/{identifier(root)}"

    def get(self, post_id):
        post = self.api("/posts/" + identifier(post_id))
        if (post.get("id") != post_id or post.get("channel_id") != self.channel
                or not isinstance(post.get("delete_at"), int)):
            raise Blocked("Post unavailable")
        if post["delete_at"]:
            raise InvalidPost("Post removed")
        return post

    def files(self, post):
        """Read only the owner's files on this post. Never follow a file URL."""
        ids = post["file_ids"]
        if (post.get("channel_id") != self.channel or post.get("user_id") != self.owner
                or post.get("delete_at") or post.get("type")
                or post.get("props", {}).get("from_webhook")):
            raise InvalidPost("Wrong file owner or channel")
        if not isinstance(ids, list) or len(ids) > 4:
            return [], [t("Up to four files per message.")]
        files, errors = [], []
        left = 65536
        for index, key in enumerate(ids, 1):
            label = t("File {index}", index=index)
            try:
                route = "/files/" + identifier(key)
                info = self.api(route + "/info")
                if (not isinstance(info, dict) or not isinstance(info.get("name"), str) or info.get("id") != key or info.get("post_id") != post["id"]
                        or info.get("user_id") != self.owner or info.get("delete_at")):
                    raise InvalidPost("Wrong attachment")
                name = re.split(r"[/\\]", info["name"])[-1]
                name = "".join(c for c in name if c.isprintable())
                # A filename can contain mentions, links or Markdown delimiters.
                name = "".join(c if c.isalnum() or c in ".- " else " " for c in name)
                label = name.strip(" .-")[:48] or label
                raw = self.api(route, byte_limit=left)
                text = raw.decode("utf-8")
                if not text.strip() or re.search(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]", text):
                    raise ValueError
                left -= len(raw)
                files.append(dict(label=label, text=text))
            except OverflowError:
                errors.append(t("{label} · Maximum total size is 64 KiB.", label=label))
            except ValueError:
                errors.append(t("{label} · Use UTF-8 text without control characters. Describe images in words.", label=label))
            except (Blocked, OSError):
                errors.append(t("{label} · Could not verify the file or its link to this post.", label=label))
        return files, errors

    def recent(self, since):
        # Channel pages start at the newest post. Find the first timestamp
        # we still need. Thread roots outside the page are absent from order.
        page = 0
        batch = {}
        previous = None
        while True:
            data = self.api(f"{self.route}/posts?page={page}&per_page=100")
            ids = data.get("order", data["posts"])
            if ids == previous:
                raise Blocked("Repeated channel page")
            previous = ids
            posts = [data["posts"][key] for key in ids]
            more = len(posts) >= 100 or data.get("has_next")
            for post in posts:
                if post["create_at"] >= since:
                    batch[post["id"]] = post
            if not posts or not more or any(p["create_at"] < since for p in posts):
                if not page:
                    yield from sorted(batch.values(), key=lambda p: (p["create_at"], p["id"]))
                    return
                break
            earliest = min(p["create_at"] for p in posts)
            batch = {key:p for key,p in batch.items() if p["create_at"] == earliest}
            page += 1
        if not batch:
            return

        # An after query can skip other posts from the same millisecond.
        # Finish that timestamp before using its last post as the anchor.
        earliest = min(p["create_at"] for p in batch.values())
        first = sorted(key for key,p in batch.items() if p["create_at"] == earliest)
        for key in first:
            yield batch[key]
        anchor = identifier(first[-1])
        page = 0
        batch.clear()
        while True:
            data = self.api(f"{self.route}/posts?after={anchor}&page={page}&per_page=100")
            ids = data.get("order", data["posts"])
            if anchor in ids or (ids and batch.keys() >= set(ids)):
                raise Blocked("Repeated channel page")
            batch.update((key, data["posts"][key]) for key in ids)
            posts = sorted(batch.values(), key=lambda p: (p["create_at"], p["id"]))
            if not ids or (len(ids) < 100 and not data.get("has_next")):
                yield from posts
                return
            complete = [p for p in posts if p["create_at"] < posts[-1]["create_at"]]
            if not complete:
                page += 1
                continue
            yield from complete
            anchor = identifier(complete[-1]["id"])
            page = 0
            batch.clear()

    def published(self,root):
        self.check()
        posts=self.api("/posts/"+identifier(root)+"/thread")["posts"]
        return {key for key,post in posts.items() if post.get("root_id")==root
                and post.get("channel_id")==self.channel and post.get("user_id")==self.bot
                and not post.get("delete_at")}

    def acknowledge(self, msg):
        self.api("/reactions", dict(user_id=self.bot, post_id=identifier(msg), emoji_name="+1"))

    def approval(self, post):
        entries=self.api("/posts/"+identifier(post)+"/reactions") or []
        return next((r["create_at"] for r in entries
                     if r.get("user_id")==self.owner and r.get("post_id")==post
                     and r.get("emoji_name")=="white_check_mark" and not r.get("delete_at")
                     and isinstance(r.get("create_at"),int)),None)

    def progress_post(self, root, msg, receipt):
        self.check()
        post = self.get(receipt)
        if (post.get("user_id") != self.bot or post.get("root_id") != root
                or post.get("props", {}).get("gladsheim_receipt") != "notice-"+msg):
            raise Blocked("Wrong progress post")
        return post

    def progress(self, root, msg, receipt, text, active, *, live=False):
        post = self.progress_post(root, msg, receipt)
        if post["message"] != text:
            # Also respect the last edit after a bridge restart.
            if live and time.time()*1000 - post.get("edit_at", 0) < 3000:
                return False
            self.api(f"/posts/{receipt}/patch", {"message": text}, method="PUT")
        # Only reconcile the two service reactions on the original question.
        route = "/posts/"+identifier(msg)+"/reactions"
        current = {r["emoji_name"] for r in self.api(route) or [] if r["user_id"] == self.bot}
        for seat, name in (("a", "eyes"), ("b", "brain")):
            if seat in active and name not in current:
                self.api("/reactions", dict(user_id=self.bot, post_id=msg, emoji_name=name))
            elif seat not in active and name in current:
                self.api(f"/users/{self.bot}{route}/{name}", method="DELETE")

    def recover(self, root, key, text):
        self.check()
        posts = self.api("/posts/"+identifier(root)+"/thread")["posts"]
        matches = [p for p in posts.values() if p.get("user_id") == self.bot
                   and p.get("channel_id") == self.channel and p.get("root_id") == root
                   and p.get("props", {}).get("gladsheim_receipt") == key
                   and p.get("delete_at") == 0 and not p.get("edit_at")
                   and p.get("message") == text]
        if len(matches) != 1:
            raise Uncertain("Delivery uncertain")
        return identifier(matches[0]["id"])

    def start_thread(self, text, key):
        self.check()
        return self.post_thread(text, key)

    def post_thread(self, text, key):
        post = self.api("/posts",dict(channel_id=self.channel,message=text,props={"gladsheim_receipt":key}))
        if (post.get("channel_id") != self.channel or post.get("user_id") != self.bot
                or post.get("root_id") or post.get("message") != text
                or post.get("props",{}).get("gladsheim_receipt") != key):
            raise Blocked("Unexpected thread receipt")
        return identifier(post["id"])

    def check_reply(self, root, readers=None):
        self.check(readers)
        origin = self.get(root)
        if origin.get("root_id") or (origin.get("user_id") != self.owner
                and not (self.desktop_origin and self.desktop_origin(origin))):
            raise Blocked("Wrong thread")

    def reply(self, root, text, key):
        post = self.api("/posts", dict(channel_id=self.channel, root_id=root, message=text,
                                       props={"gladsheim_receipt": key}))
        if (post.get("channel_id"), post.get("root_id"), post.get("user_id")) != (
                self.channel, root, self.bot):
            raise Blocked("Unexpected receipt")
        return identifier(post["id"])


def setup_problem(error):
    """What to correct after a failed read check."""
    if isinstance(error, ssl.SSLCertVerificationError):
        return ("The certificate of the server is not trusted. For your own CA set SSL_CERT_FILE to a file "
                "with this CA and the CAs of the system")
    if isinstance(error, KeyError):
        return f"Missing {error} in the settings"
    return {
        "Mattermost HTTP 401": "The access token is wrong, expired or revoked",
        "Mattermost HTTP 403": "The service account cannot read the channel. Add it to the team and the channel",
        "Mattermost HTTP 404": "Mattermost does not know this channel or user, or hides it from the service account",
        "Channel or audience changed": "The settings do not match. The token must belong to bot, owner and bot "
                                       "must be members and the channel must be private and in team",
    }.get(str(error), str(error) or type(error).__name__)


def settings(origin, credential, channel, owner):
    """The settings for a private channel of this service account, found by their names."""
    server = Channel.__new__(Channel)
    server.connect(origin, credential)
    names = [n.removeprefix("@").lower() for n in (channel, owner)]
    if not all(re.fullmatch(r"[a-z0-9._-]+", n) for n in names):
        raise Blocked("Use the names from the address of the channel and from your profile")
    rooms = [c for team in server.api("/users/me/teams") for c in server.api(f"/users/me/teams/{identifier(team['id'])}/channels")
             if c["name"] == names[0] and c["type"] == "P"]
    if len({c["id"] for c in rooms}) != 1:
        raise Blocked(f"Found {len(rooms)} private channels {names[0]} with this service account. Add it to the team and "
                      "the channel, and use the name from the address of the channel")
    return dict(url=origin, team=rooms[0]["team_id"], channel=rooms[0]["id"],
                owner=server.api("/users/username/" + names[1])["id"], bot=server.api("/users/me")["id"],
                language="en", conversation=False, shared_defaults=True)


def main(*args):
    try:
        if args[:1] == ("--settings",) and len(args) == 5:
            print(json.dumps(settings(*args[1:]), indent=2))
            return
        if len(args) != 2:
            return "Usage: transport.py room.json TOKEN_FILE\n       transport.py --settings URL TOKEN_FILE CHANNEL YOUR_NAME"
        return verify(*args)
    except (Blocked, OSError, ValueError, KeyError) as error:
        return "Not verified. " + setup_problem(error) + "."


def verify(path, credential):
    channel = Channel(json.loads(Path(path).read_text()), credential)
    channel.readers = channel.members()
    channel.check()
    list(channel.recent(int(time.time()*1000)))
    print(f"Private channel, operator, service identity and read access verified. Further members: {len(channel.readers)}.")


if __name__ == "__main__":
    import sys
    sys.exit(main(*sys.argv[1:]))
