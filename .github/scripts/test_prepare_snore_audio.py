"""Unit tests for scripts/prepare-snore-audio.py RMS, window, and spawn guards."""

import importlib.util
import os
from pathlib import Path
import subprocess
import unittest
from unittest import mock

try:
    import numpy as np
except ModuleNotFoundError:
    np = None

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/prepare-snore-audio.py"


def load_module():
    spec = importlib.util.spec_from_file_location("prepare_snore_audio", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


@unittest.skipIf(np is None, "numpy is not installed")
class PrepareSnoreAudioTests(unittest.TestCase):
    def setUp(self):
        self.snore = load_module()
        self.hop = self.snore.RATE // 20

    def test_active_rms_includes_final_complete_frame(self):
        samples = np.concatenate([
            np.zeros(self.hop, dtype=np.float64),
            np.full(self.hop, 0.5, dtype=np.float64),
        ])
        self.assertAlmostEqual(self.snore.active_rms(samples), 0.5, places=6)

    def test_active_rms_rejects_short_silent_and_non_finite_buffers(self):
        with self.assertRaisesRegex(ValueError, "shorter"):
            self.snore.active_rms(np.zeros(self.hop - 1, dtype=np.float64))
        with self.assertRaisesRegex(ValueError, "silent"):
            self.snore.active_rms(np.zeros(self.hop * 2, dtype=np.float64))
        bad = np.full(self.hop, 0.2, dtype=np.float64)
        bad[0] = np.nan
        with self.assertRaisesRegex(ValueError, "non-finite"):
            self.snore.active_rms(bad)

    def test_decode_rejects_window_shorter_than_fades_and_passes_hidden_flag_on_windows(self):
        with mock.patch.object(self.snore.shutil, "which", return_value="ffmpeg"):
            with self.assertRaisesRegex(ValueError, "fade"):
                self.snore.decode(0.0, self.snore.FADE_IN_SECONDS + self.snore.FADE_OUT_SECONDS)

            captured = {}

            def fake_run(argv, **kwargs):
                captured["argv"] = argv
                captured["kwargs"] = kwargs
                return mock.Mock(stdout=np.zeros(self.hop, dtype="<f4").tobytes())

            with mock.patch.object(self.snore.subprocess, "run", side_effect=fake_run):
                decoded = self.snore.decode(0.0, 1.0)
            self.assertEqual(len(decoded), self.hop)
            if os.name == "nt":
                self.assertEqual(captured["kwargs"].get("creationflags"), subprocess.CREATE_NO_WINDOW)
            else:
                self.assertNotIn("creationflags", captured["kwargs"])


if __name__ == "__main__":
    unittest.main()
