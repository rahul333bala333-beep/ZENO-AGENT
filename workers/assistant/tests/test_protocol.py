import json

import pytest

from zeno_assistant.protocol import MAX_LINE, ProtocolError, encode, parse_line, reply

RID = "req_" + "a" * 32


def line(**kw):
    m = {"v": 1, "request_id": RID, "type": "hello"}
    m.update(kw)
    return json.dumps(m)


def test_valid_hello():
    assert parse_line(line())["type"] == "hello"


@pytest.mark.parametrize(
    "bad",
    [
        line(approve=True),  # unknown field fails closed
        line(type="exec"),  # unknown type
        line(request_id="req_123"),  # bad id
        line(v=2),
        line(language="fr"),
        line(timeout_ms=10),
        "[1,2,3]",
        "not json",
    ],
)
def test_rejects(bad):
    with pytest.raises(ProtocolError):
        parse_line(bad)


def test_size_limit():
    with pytest.raises(ProtocolError):
        parse_line(b"x" * (MAX_LINE + 1))


def test_reply_roundtrip():
    data = encode(reply(RID, "transcript", text="open notepad", detected_language="en", language_probability=0.9))
    assert data.endswith(b"\n")
    assert parse_line(data.rstrip(b"\n"))["text"] == "open notepad"
