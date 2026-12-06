#!/usr/bin/env python3
"""Summarize Cargo test result lines; a green zero-test run is not evidence."""
import os
import pathlib
import re
import sys

log = pathlib.Path('workspace-test.log').read_text(encoding='utf-8', errors='replace')
rows = re.findall(r'test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out', log)
if not rows:
    print('::error::No Cargo test result lines found')
    sys.exit(1)
counts = [sum(int(row[i]) for row in rows) for i in range(1, 6)]
text = f'{os.environ.get("RUNNER_OS", "unknown")}: {counts[0]} passed, {counts[1]} failed, {counts[2]} ignored, {counts[3]} measured, {counts[4]} filtered out across {len(rows)} result groups.'
print(f'::notice title=Workspace test counts::{text}')
pathlib.Path('workspace-summary.txt').write_text(text + '\n', encoding='utf-8')
if os.environ.get('GITHUB_STEP_SUMMARY'):
    with open(os.environ['GITHUB_STEP_SUMMARY'], 'a', encoding='utf-8') as f:
        f.write('### ' + text + '\n')
if not counts[0] or counts[1] or any(row[0] != 'ok' for row in rows):
    sys.exit(1)
