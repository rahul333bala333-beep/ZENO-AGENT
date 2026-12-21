"""Planner 2: provider adapters return one validated command suggestion.
No network: HTTP is replaced with a recorder."""

from __future__ import annotations

import json

import pytest

from zeno_assistant import planner
from zeno_assistant.planner import PlannerRejected, ProviderError, local_endpoint, suggest, validate_suggestion
from zeno_assistant.protocol import ProtocolError, parse_line

RID = "req_" + "a" * 32


def test_suggestion_is_strict():
    ok = validate_suggestion('{"command": "set the volume to 30", "clarification": null, "confidence": 0.9}')
    assert ok == {"command": "set the volume to 30", "clarification": None, "confidence": 0.9}
    # Code fences around JSON are tolerated; extra fields are not.
    assert validate_suggestion('```json\n{"command": "mute", "clarification": null, "confidence": 1}\n```')["command"] == "mute"
    with pytest.raises(PlannerRejected):
        validate_suggestion('{"command": "mute", "confidence": 1, "tool": "shell.exec"}')
    with pytest.raises(PlannerRejected):
        validate_suggestion('{"command": "a\\nb", "confidence": 1}')
    with pytest.raises(PlannerRejected):
        validate_suggestion("rm -rf /")
    assert validate_suggestion('{"command": "  ", "clarification": "Which app?", "confidence": 0.2}')["command"] is None


def test_ollama_must_be_local():
    assert local_endpoint(None) == "http://127.0.0.1:11434"
    assert local_endpoint("http://localhost:11434/") == "http://localhost:11434"
    for bad in ["http://10.0.0.5:11434", "https://evil.example.com", "file:///c:/x", "http://localhost:11434/api/../../x"]:
        with pytest.raises(PlannerRejected):
            local_endpoint(bad)


class Recorder:
    def __init__(self, response):
        self.calls = []
        self.response = response

    def __call__(self, url, body, headers, timeout_s):
        self.calls.append((url, body, headers))
        return self.response


@pytest.mark.parametrize(
    "provider,response,url_part,header",
    [
        ("ollama", {"message": {"content": '{"command":"mute","clarification":null,"confidence":0.9}'}}, "127.0.0.1:11434/api/chat", None),
        ("claude", {"content": [{"type": "text", "text": '{"command":"mute","clarification":null,"confidence":0.9}'}]}, "api.anthropic.com/v1/messages", "x-api-key"),
        ("openai", {"choices": [{"message": {"content": '{"command":"mute","clarification":null,"confidence":0.9}'}}]}, "api.openai.com/v1/chat/completions", "authorization"),
        ("gemini", {"candidates": [{"content": {"parts": [{"text": '{"command":"mute","clarification":null,"confidence":0.9}'}]}}]}, "generativelanguage.googleapis.com", "x-goog-api-key"),
    ],
)
def test_each_provider_sends_only_the_request_and_examples(monkeypatch, provider, response, url_part, header):
    rec = Recorder(response)
    monkeypatch.setattr(planner, "_post", rec)
    cfg = {"provider": provider, "model": "m", "credential": "sk-test-not-real", "examples": ["mute", "set the volume to 30"]}
    out = suggest(cfg, "it's too loud")
    assert out["command"] == "mute"
    url, body, headers = rec.calls[0]
    assert url_part in url
    sent = json.dumps(body)
    assert "it's too loud" in sent and "set the volume to 30" in sent
    assert "sk-test-not-real" not in sent and "sk-test-not-real" not in url, "the key travels only in a header"
    if header:
        assert any("sk-test-not-real" in v for v in headers.values())
        assert header in headers


def test_cloud_providers_need_a_saved_key(monkeypatch):
    monkeypatch.setattr(planner, "_post", Recorder({}))
    for p in ("claude", "openai", "gemini"):
        with pytest.raises(PlannerRejected):
            suggest({"provider": p, "model": "m", "credential": None}, "x")


def test_provider_errors_never_echo_the_key(monkeypatch):
    def boom(*a, **k):
        raise ProviderError("can't reach the provider (gaierror)")

    monkeypatch.setattr(planner, "_post", boom)
    with pytest.raises(ProviderError) as e:
        suggest({"provider": "openai", "model": "m", "credential": "sk-secret-123"}, "x")
    assert "sk-secret-123" not in str(e.value)


def test_protocol_validates_planner_field():
    ok = parse_line(json.dumps({"v": 1, "request_id": RID, "type": "plan", "text": "hi", "planner": {"provider": "ollama", "model": "llama3.2", "examples": ["mute"]}}))
    assert ok["planner"]["provider"] == "ollama"
    for bad in [
        {"provider": "shell", "model": "x"},
        {"provider": "ollama", "model": ""},
        {"provider": "ollama", "model": "m", "extra": 1},
        {"provider": "ollama", "model": "m", "examples": ["x" * 500]},
    ]:
        with pytest.raises(ProtocolError):
            parse_line(json.dumps({"v": 1, "request_id": RID, "type": "plan", "planner": bad}))
