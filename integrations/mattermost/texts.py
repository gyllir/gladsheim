"""Channel messages. Load the bridge language once at startup."""
import json
import re
from pathlib import Path


_catalog = {}
current = "en"


def load(language):
    global _catalog, current
    if not isinstance(language, str) or not re.fullmatch("[a-z]{2}", language):
        raise SystemExit("language must be two lower-case letters, such as en or de")
    catalog = {}
    if language != "en":
        try:
            with Path(__file__).with_name(language + ".json").open(encoding="utf-8") as source:
                catalog = json.load(source)
        except (OSError, ValueError) as error:
            raise SystemExit(f"Cannot load language {language}: {error}") from error
    _catalog, current = catalog, language


def t(text, /, **values):
    return _catalog.get(text, text).format(**values)
