# SPDX-License-Identifier: GPL-3.0-only
import hashlib
from pathlib import Path
import tempfile
import unittest

from verify import manifest, runtime_sources, sections


class Verify(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.payload = self.root/'package'
        self.payload.write_bytes(b'abc')
        self.sums = self.root/'SHA256SUMS'
        self.sums.write_text(hashlib.sha256(b'abc').hexdigest()+' *package\n')

    def test_runtime_pins_with_mirrors(self):
        script = Path(__file__).with_name('runtime-sources.sh').read_text()
        entries = runtime_sources(script)
        self.assertIn('musl-1.2.5.tar.gz', dict(entries))
        name, digest = entries[0]
        for invalid in [script.replace(digest, digest[:-1]), script.replace(name, entries[1][0])]:
            with self.assertRaises(ValueError):
                runtime_sources(invalid)

    def test_hash_and_payload(self):
        manifest(self.root)
        self.payload.write_bytes(b'changed')
        with self.assertRaises(ValueError):
            manifest(self.root)

    def test_extra_and_duplicate(self):
        extra = self.root/'.SRCINFO'
        extra.touch()
        with self.assertRaises(ValueError):
            manifest(self.root)
        extra.unlink()
        self.sums.write_text(self.sums.read_text()*2)
        with self.assertRaises(ValueError):
            manifest(self.root)

    def test_notice_order_preserves_content(self):
        self.payload.write_bytes(b'\n===== a =====\nx\n===== b =====\ny')
        expected = sections(self.payload)
        self.payload.write_bytes(b'\n===== b =====\ny\n===== a =====\nx')
        self.assertEqual(expected, sections(self.payload))
        self.payload.write_bytes(b'\n===== a =====\nx')
        self.assertNotEqual(expected, sections(self.payload))


if __name__ == '__main__':
    unittest.main()
