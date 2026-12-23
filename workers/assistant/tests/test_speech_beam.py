from zeno_assistant.speech import beam_for, quality_gate


def test_only_sentences_on_a_gpu_use_the_wide_search(monkeypatch):
    monkeypatch.delenv("ZENO_WHISPER_BEAM", raising=False)
    assert beam_for(10 * 16000, "cuda") == 5
    assert beam_for(2 * 16000, "cuda") == 1
    assert beam_for(10 * 16000, "cpu") == 1
    monkeypatch.setenv("ZENO_WHISPER_BEAM", "3")
    assert beam_for(16000, "cpu") == 3


def test_a_repetition_loop_is_never_accepted():
    # Seen on a real recording: one word repeated, compression ratio 13.9.
    assert quality_gate(0.1, -0.3, 13.9, "சுற்றுச் " * 20) == "unclear"


def test_small_memory_pcs_leave_out_mkl(monkeypatch):
    from zeno_assistant import speech

    assert speech.total_ram_gb() > 1
    monkeypatch.delenv("CT2_USE_MKL", raising=False)
    assert not speech.save_memory(16) and "CT2_USE_MKL" not in speech.os.environ
    assert not speech.save_memory(0), "unknown memory changes nothing"
    assert speech.save_memory(7.7) and speech.os.environ["CT2_USE_MKL"] == "0"
    monkeypatch.setenv("CT2_USE_MKL", "1")
    speech.save_memory(7.7)
    assert speech.os.environ["CT2_USE_MKL"] == "1", "an explicit choice wins"
