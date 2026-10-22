"""Run the extension integration suite with required real FTS checks."""

import os
from pathlib import Path
import subprocess
import sys

subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-v"],
               cwd=Path(__file__).resolve().parents[1],
               env=dict(os.environ, DUCK_PINYIN_TEST_FTS="1"), check=True)
