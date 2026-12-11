import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "python")))
import embed_fonts  # noqa: E402


class EmbedFontsUnitTest(unittest.TestCase):
    def test_strip_subset_prefix(self):
        self.assertEqual(embed_fonts.strip_subset_prefix("/ABCDEF+FZXBSK--GBK1-0"), "FZXBSK--GBK1-0")
        self.assertEqual(embed_fonts.strip_subset_prefix("FangSong_GB2312"), "FangSong_GB2312")

    def test_build_font_index_and_resolve_with_custom_dirs(self):
        with tempfile.TemporaryDirectory() as primary, tempfile.TemporaryDirectory() as extra:
            (Path(primary) / "方正小标宋_GBK.TTF").write_bytes(b"primary")
            (Path(primary) / "仿宋_常规.ttf").write_bytes(b"primary-fs")
            # extra dir 优先级高于 primary，且补充新字体
            (Path(extra) / "方正小标宋_GBK.TTF").write_bytes(b"extra-override")
            (Path(extra) / "Kaiti_GB2312.ttf").write_bytes(b"kaiti")

            idx = embed_fonts.build_font_index(search_dirs=[primary], extra_dirs=[extra])
            self.assertEqual(
                embed_fonts.resolve_font_path("FZXBSK--GBK1-0", idx),
                os.path.join(extra, "方正小标宋_GBK.TTF"),
            )
            self.assertEqual(
                embed_fonts.resolve_font_path("FangSong_GB2312", idx),
                os.path.join(primary, "仿宋_常规.ttf"),
            )
            self.assertEqual(
                embed_fonts.resolve_font_path("KaiTi_GB2312", idx),
                os.path.join(extra, "Kaiti_GB2312.ttf"),
            )
            self.assertIsNone(embed_fonts.resolve_font_path("NonExistentFont", idx))

    def test_check_fonts_reports_resolved_and_missing(self):
        with tempfile.TemporaryDirectory() as font_dir:
            (Path(font_dir) / "黑体_常规.ttf").write_bytes(b"simhei")
            report = embed_fonts.check_fonts(search_dirs=[font_dir])
            self.assertEqual(report["indexed_count"], 1)
            self.assertEqual(
                report["fonts"]["SimHei"],
                os.path.join(font_dir, "黑体_常规.ttf"),
            )
            self.assertIsNone(report["fonts"]["FZXBSK--GBK1-0"])

    def test_build_tounicode_cmap(self):
        cmap = embed_fonts.build_tounicode_cmap([0x4E2D, 0x6587]).decode("ascii")
        self.assertIn("<4E2D> <4E2D>", cmap)
        self.assertIn("<6587> <6587>", cmap)
        self.assertIn("2 beginbfchar", cmap)


if __name__ == "__main__":
    unittest.main()
