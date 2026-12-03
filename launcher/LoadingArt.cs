// The picture behind the loading screen (Loading.cs). In this order, each failure going on to the next:
//
//  1. the player's own picture ("Loading picture" in the launcher; launcher.ini loading_picture);
//  2. the splash picture of the player's own copy of the title: the file its MicrosoftGame.Config names in
//     ShellVisuals' SplashScreenImage. It is read from the game folder each time and is never copied, cached
//     or written anywhere;
//  3. a landscape drawn here from code, around the head of the Foxhound mark (Mark.cs). No picture is kept in
//     the repository or the release (docs/asset-policy.md).
//
// Both files are untrusted input: limits on bytes and dimensions hold before Windows' decoder sees anything
// (only PNG, JPEG and BMP, told by their first bytes and not by the name), and the configuration can only name
// a plain file directly in the game folder.
using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Xml;

namespace Foxhound
{
    static class LoadingArt
    {
        const int MostBytes = 32 * 1024 * 1024;
        const int MostConfigBytes = 1024 * 1024;
        const int LeastSide = 64, MostSide = 8192;
        const long MostPixels = 34L * 1000 * 1000;   // 8K

        // The picture, and which of the three it is ("own", "splash" or "drawn"). Never throws for a bad file.
        public static Bitmap Choose(string ownPicture, string gameFolder, Size window, out string source)
        {
            string why;
            if (!string.IsNullOrEmpty(ownPicture))
            {
                Bitmap own = Load(ownPicture, out why);
                if (own != null) { source = "own"; return own; }
            }
            string splash = SplashFile(gameFolder);
            if (splash != null)
            {
                Bitmap given = Load(splash, out why);
                if (given != null) { source = "splash"; return given; }
            }
            source = "drawn";
            return Draw(window.Width, window.Height);
        }

        // The splash picture's path in the game folder, or null: no configuration, none named, or a name that is
        // anything but a plain picture file directly in that folder.
        public static string SplashFile(string gameFolder)
        {
            try
            {
                if (string.IsNullOrEmpty(gameFolder)) return null;
                byte[] config = ReadLimited(Path.Combine(gameFolder, "MicrosoftGame.Config"), MostConfigBytes);
                if (config == null) return null;
                XmlReaderSettings safe = new XmlReaderSettings();
                safe.DtdProcessing = DtdProcessing.Prohibit;
                safe.XmlResolver = null;
                safe.MaxCharactersInDocument = MostConfigBytes;
                string name = null;
                using (XmlReader r = XmlReader.Create(new MemoryStream(config), safe))
                    while (name == null && r.Read())
                        if (r.NodeType == XmlNodeType.Element && r.LocalName == "ShellVisuals") name = r.GetAttribute("SplashScreenImage") ?? "";
                if (!PlainPictureName(name)) return null;
                string path = Path.Combine(gameFolder, name);
                FileInfo f = new FileInfo(path);
                if (!f.Exists || (f.Attributes & (FileAttributes.Directory | FileAttributes.ReparsePoint | FileAttributes.Device)) != 0) return null;
                return path;
            }
            catch (Exception) { return null; }
        }

        public static bool PlainPictureName(string name)
        {
            return name != null && name.Length <= 128
                && Regex.IsMatch(name, @"\A[\p{L}\p{Nd}_][\p{L}\p{Nd}_ .\-]*\.(png|jpg|jpeg|bmp)\z", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)
                // (Windows' device names, with any extension.)
                && !Regex.IsMatch(name, @"\A(con|prn|aux|nul|conin\$|conout\$|com\d|lpt\d)\s*\.", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        }

        static byte[] ReadLimited(string path, int most)
        {
            using (FileStream f = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            {
                if (f.Length <= 0 || f.Length > most) return null;
                byte[] all = new byte[(int)f.Length];
                int at = 0, n;
                while (at < all.Length && (n = f.Read(all, at, all.Length - at)) > 0) at += n;
                return at == all.Length ? all : null;
            }
        }

        // A picture file, or null and what is wrong with it.
        public static Bitmap Load(string path, out string why)
        {
            why = "";
            try
            {
                if (!File.Exists(path)) { why = "The file is not there."; return null; }
                byte[] bytes = ReadLimited(path, MostBytes);
                if (bytes == null) { why = "The file is empty or larger than 32 MB."; return null; }
                Size size;
                if (!Dimensions(bytes, out size)) { why = "It is not a PNG, JPEG or BMP picture."; return null; }
                if (size.Width < LeastSide || size.Height < LeastSide || size.Width > MostSide || size.Height > MostSide || (long)size.Width * size.Height > MostPixels)
                {
                    why = "Its size is " + size.Width + " x " + size.Height + "; from " + LeastSide + " x " + LeastSide + " up to 7680 x 4320 can be used.";
                    return null;
                }
                using (MemoryStream m = new MemoryStream(bytes, false))
                using (Image decoded = Image.FromStream(m, false, true))
                {
                    if (decoded.Width != size.Width || decoded.Height != size.Height) { why = "The picture is damaged."; return null; }
                    // A copy of its own: the decoder's keeps the stream and decodes again at every use.
                    Bitmap copy = new Bitmap(size.Width, size.Height, PixelFormat.Format32bppPArgb);
                    try
                    {
                        using (Graphics g = Graphics.FromImage(copy))
                        {
                            g.Clear(Color.FromArgb(16, 17, 21));   // (behind see-through parts)
                            g.DrawImage(decoded, new Rectangle(0, 0, size.Width, size.Height), 0, 0, size.Width, size.Height, GraphicsUnit.Pixel);
                        }
                        Turn(decoded, copy);
                        return copy;
                    }
                    catch (Exception) { copy.Dispose(); throw; }
                }
            }
            catch (Exception e) { why = "The picture could not be read (" + e.Message.Trim() + ")."; return null; }
        }

        // A photograph's note on which way is up (EXIF orientation).
        static void Turn(Image from, Bitmap copy)
        {
            const int orientation = 0x0112;
            if (Array.IndexOf(from.PropertyIdList, orientation) < 0) return;
            byte[] v = from.GetPropertyItem(orientation).Value;
            if (v == null || v.Length < 2) return;
            switch (v[0] | v[1] << 8)
            {
                case 2: copy.RotateFlip(RotateFlipType.RotateNoneFlipX); break;
                case 3: copy.RotateFlip(RotateFlipType.Rotate180FlipNone); break;
                case 4: copy.RotateFlip(RotateFlipType.RotateNoneFlipY); break;
                case 5: copy.RotateFlip(RotateFlipType.Rotate90FlipX); break;
                case 6: copy.RotateFlip(RotateFlipType.Rotate90FlipNone); break;
                case 7: copy.RotateFlip(RotateFlipType.Rotate270FlipX); break;
                case 8: copy.RotateFlip(RotateFlipType.Rotate270FlipNone); break;
            }
        }

        // Width and height from the file's own header, before anything is decoded.
        public static bool Dimensions(byte[] b, out Size size)
        {
            size = Size.Empty;
            if (b.Length >= 33 && b[0] == 0x89 && b[1] == 'P' && b[2] == 'N' && b[3] == 'G' && b[4] == 13 && b[5] == 10 && b[6] == 26 && b[7] == 10)
            {
                if (b[12] != 'I' || b[13] != 'H' || b[14] != 'D' || b[15] != 'R') return false;
                return Sane(Big32(b, 16), Big32(b, 20), out size);
            }
            if (b.Length >= 54 && b[0] == 'B' && b[1] == 'M')
            {
                if (BitConverter.ToInt32(b, 14) < 40) return false;
                long h = BitConverter.ToInt32(b, 22);
                return Sane(BitConverter.ToInt32(b, 18), Math.Abs(h), out size);
            }
            if (b.Length >= 4 && b[0] == 0xFF && b[1] == 0xD8 && b[2] == 0xFF)
            {
                int at = 2;
                while (at + 9 < b.Length)
                {
                    if (b[at] != 0xFF) return false;
                    int marker = b[at + 1];
                    if (marker == 0xFF) { at++; continue; }                                           // padding
                    if (marker == 0x01 || (marker >= 0xD0 && marker <= 0xD7)) { at += 2; continue; }   // no length
                    if (marker == 0xD9 || marker == 0xDA) return false;                               // the picture before its size
                    if (marker >= 0xC0 && marker <= 0xCF && marker != 0xC4 && marker != 0xC8 && marker != 0xCC)
                        return Sane(b[at + 7] << 8 | b[at + 8], b[at + 5] << 8 | b[at + 6], out size);
                    int length = b[at + 2] << 8 | b[at + 3];
                    if (length < 2) return false;
                    at += 2 + length;
                }
            }
            return false;
        }

        static long Big32(byte[] b, int at) { return (long)b[at] << 24 | (long)b[at + 1] << 16 | (long)b[at + 2] << 8 | b[at + 3]; }

        static bool Sane(long w, long h, out Size size)
        {
            bool ok = w > 0 && h > 0 && w <= int.MaxValue && h <= int.MaxValue;
            size = ok ? new Size((int)w, (int)h) : Size.Empty;
            return ok;
        }

        // ---- the drawn landscape: the fox's head, dark, in front of a low sun, behind ridges in haze ----

        // The drawing's own coordinates are 1600 x 900.
        public static Bitmap Draw(int width, int height)
        {
            Bitmap b = new Bitmap(width, height, PixelFormat.Format32bppPArgb);
            try
            {
                using (Graphics g = Graphics.FromImage(b))
                {
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                    float k = Math.Max(width / 1600f, height / 900f);
                    g.TranslateTransform((width - 1600 * k) / 2, (height - 900 * k) / 2);
                    g.ScaleTransform(k, k);
                    Sky(g);
                    Head(g, 800, 366, 620);
                    Ridges(g);
                }
                return b;
            }
            catch (Exception) { b.Dispose(); throw; }
        }

        static Color Rgb(int r, int g, int b) { return Color.FromArgb(r, g, b); }

        static void Sky(Graphics g)
        {
            using (LinearGradientBrush sky = new LinearGradientBrush(new Rectangle(0, -2, 1600, 904), Color.Black, Color.Black, 90f))
            {
                ColorBlend c = new ColorBlend();
                c.Positions = new float[] { 0f, 0.22f, 0.42f, 0.58f, 0.70f, 1f };
                c.Colors = new Color[] { Rgb(17, 20, 28), Rgb(33, 35, 45), Rgb(72, 56, 56), Rgb(146, 84, 52), Rgb(206, 122, 58), Rgb(120, 66, 40) };
                sky.InterpolationColors = c;
                g.FillRectangle(sky, -10, -10, 1620, 920);
            }
            // Stars, fewer and fainter towards the light.
            Random r = new Random(41);
            for (int i = 0; i < 170; i++)
            {
                float x = (float)r.NextDouble() * 1600, y = (float)Math.Pow(r.NextDouble(), 1.5) * 330, s = 0.7f + (float)Math.Pow(r.NextDouble(), 4) * 1.7f;
                int a = (int)((1 - y / 350) * (50 + r.Next(130)));
                using (SolidBrush star = new SolidBrush(Color.FromArgb(a, 255, 240, 220))) g.FillEllipse(star, x, y, s, s);
            }
            Glow(g, 800, 400, 760, Color.FromArgb(150, 255, 150, 60));
            Glow(g, 800, 400, 430, Color.FromArgb(120, 255, 190, 100));
            using (GraphicsPath disc = new GraphicsPath())
            {
                disc.AddEllipse(800 - 292, 392 - 292, 584, 584);
                using (LinearGradientBrush sun = new LinearGradientBrush(new Rectangle(500, 98, 600, 590), Rgb(255, 214, 140), Rgb(232, 116, 44), 90f)) g.FillPath(sun, disc);
            }
            // Thin bands of cloud across the sky and the sun.
            Cloud(g, 330, 226, 598, 15, Color.FromArgb(43, 250, 176, 104));
            Cloud(g, 1230, 188, 701, 17, Color.FromArgb(35, 250, 176, 104));
            Cloud(g, 1330, 300, 529, 19, Color.FromArgb(53, 255, 190, 116));
            Cloud(g, 220, 340, 644, 22, Color.FromArgb(53, 255, 190, 116));
            Cloud(g, 1080, 418, 713, 17, Color.FromArgb(37, 255, 206, 140));
            Cloud(g, 480, 448, 598, 15, Color.FromArgb(37, 255, 206, 140));
        }

        static void Glow(Graphics g, float x, float y, float radius, Color middle)
        {
            using (GraphicsPath p = new GraphicsPath())
            {
                p.AddEllipse(x - radius, y - radius, 2 * radius, 2 * radius);
                using (PathGradientBrush b = new PathGradientBrush(p))
                {
                    b.CenterPoint = new PointF(x, y);
                    ColorBlend c = new ColorBlend();
                    c.Positions = new float[] { 0f, 0.35f, 0.7f, 1f };   // from the edge inwards
                    c.Colors = new Color[] { Color.FromArgb(0, middle), Color.FromArgb(middle.A / 7, middle), Color.FromArgb(middle.A / 2, middle), middle };
                    b.InterpolationColors = c;
                    g.FillPath(b, p);
                }
            }
        }

        static void Cloud(Graphics g, float x, float y, float length, float thick, Color colour)
        {
            GraphicsState was = g.Save();
            g.TranslateTransform(x, y);
            g.ScaleTransform(length / 2, thick);
            Glow(g, 0, 0, 1, colour);
            g.Restore(was);
        }

        // A point of the mark's unit square, on the head drawn `size` wide around (cx, cy).
        static PointF At(float cx, float cy, float size, float x, float y) { return new PointF(cx + (x - 0.5f) * size, cy + (y - 0.5f) * size); }

        static void Facet(Graphics g, float cx, float cy, float size, Color colour, params float[] p)
        {
            foreach (bool mirrored in new bool[] { false, true })
            {
                PointF[] q = new PointF[p.Length / 2];
                for (int i = 0; i < q.Length; i++) q[i] = At(cx, cy, size, mirrored ? 1 - p[2 * i] : p[2 * i], p[2 * i + 1]);
                // The light comes from behind and a little from the left: the right half is darker.
                Color c = mirrored ? Rgb(colour.R * 76 / 100, colour.G * 76 / 100, colour.B * 80 / 100) : colour;
                using (SolidBrush b = new SolidBrush(c)) g.FillPolygon(b, q);
                using (Pen seam = new Pen(c, 0.8f)) { seam.LineJoin = LineJoin.Round; g.DrawPolygon(seam, q); }
            }
        }

        // The mark's head (the same outline: ears, cheeks, chin), cut into facets and lit from behind.
        static void Head(Graphics g, float cx, float cy, float size)
        {
            float[] outline = { 0.14f, 0.10f, 0.40f, 0.32f, 0.60f, 0.32f, 0.86f, 0.10f, 0.88f, 0.54f, 0.50f, 0.90f, 0.12f, 0.54f };
            PointF[] o = new PointF[outline.Length / 2];
            for (int i = 0; i < o.Length; i++) o[i] = At(cx, cy, size, outline[2 * i], outline[2 * i + 1]);
            // Light around the edge.
            for (int i = 0; i < 12; i++)
                using (Pen halo = new Pen(Color.FromArgb(9, 255, 206, 140), 15 - 1.1f * i)) { halo.LineJoin = LineJoin.Round; g.DrawPolygon(halo, o); }
            using (SolidBrush b = new SolidBrush(Rgb(46, 33, 33))) g.FillPolygon(b, o);
            Facet(g, cx, cy, size, Rgb(124, 66, 36), 0.14f, 0.10f, 0.40f, 0.32f, 0.34f, 0.33f, 0.20f, 0.21f);               // the ear's lit rim
            Facet(g, cx, cy, size, Rgb(92, 52, 36), 0.14f, 0.10f, 0.20f, 0.21f, 0.21f, 0.40f, 0.125f, 0.43f);               // the ear's outside
            Facet(g, cx, cy, size, Rgb(26, 22, 27), 0.20f, 0.21f, 0.34f, 0.33f, 0.21f, 0.40f);                              // inside the ear
            Facet(g, cx, cy, size, Rgb(104, 58, 37), 0.40f, 0.32f, 0.50f, 0.32f, 0.50f, 0.44f);                             // forehead
            Facet(g, cx, cy, size, Rgb(82, 47, 35), 0.40f, 0.32f, 0.50f, 0.44f, 0.43f, 0.48f, 0.34f, 0.33f);
            Facet(g, cx, cy, size, Rgb(68, 41, 35), 0.34f, 0.33f, 0.43f, 0.48f, 0.27f, 0.43f, 0.21f, 0.40f);                // brow
            Facet(g, cx, cy, size, Rgb(80, 45, 34), 0.125f, 0.43f, 0.21f, 0.40f, 0.27f, 0.43f, 0.29f, 0.50f, 0.12f, 0.54f); // temple
            Facet(g, cx, cy, size, Rgb(56, 37, 35), 0.12f, 0.54f, 0.29f, 0.50f, 0.41f, 0.54f, 0.40f, 0.60f);                // cheek
            Facet(g, cx, cy, size, Rgb(90, 51, 36), 0.50f, 0.44f, 0.43f, 0.48f, 0.41f, 0.54f, 0.40f, 0.60f, 0.50f, 0.70f);  // the nose's bridge
            Facet(g, cx, cy, size, Rgb(150, 118, 98), 0.12f, 0.54f, 0.40f, 0.60f, 0.31f, 0.72f);                            // the light lower face
            Facet(g, cx, cy, size, Rgb(124, 96, 84), 0.40f, 0.60f, 0.50f, 0.70f, 0.42f, 0.79f, 0.31f, 0.72f);
            Facet(g, cx, cy, size, Rgb(104, 80, 74), 0.31f, 0.72f, 0.42f, 0.79f, 0.50f, 0.90f);
            Facet(g, cx, cy, size, Rgb(138, 108, 92), 0.50f, 0.70f, 0.50f, 0.79f, 0.42f, 0.79f);
            Facet(g, cx, cy, size, Rgb(20, 17, 21), 0.42f, 0.79f, 0.50f, 0.79f, 0.50f, 0.90f);                              // nose
            // Eyes: dark sockets, an ember in each.
            Facet(g, cx, cy, size, Rgb(20, 17, 21), 0.27f, 0.43f, 0.43f, 0.48f, 0.41f, 0.54f, 0.29f, 0.50f);
            foreach (float side in new float[] { 0f, 1f })
            {
                PointF e = At(cx, cy, size, side == 0f ? 0.357f : 0.643f, 0.490f);
                Glow(g, e.X, e.Y, size * 0.085f, Color.FromArgb(150, 255, 140, 40));
                float[] slit = { 0.305f, 0.462f, 0.412f, 0.497f, 0.398f, 0.522f, 0.318f, 0.490f };
                PointF[] q = new PointF[4];
                for (int i = 0; i < 4; i++) q[i] = At(cx, cy, size, side == 0f ? slit[2 * i] : 1 - slit[2 * i], slit[2 * i + 1]);
                using (SolidBrush b = new SolidBrush(Rgb(255, 178, 74))) g.FillPolygon(b, q);
            }
            // The edge the sun catches: the ears and the crown.
            using (Pen rim = new Pen(Color.FromArgb(225, 255, 214, 150), 2.6f))
            {
                rim.LineJoin = LineJoin.Round; rim.StartCap = LineCap.Round; rim.EndCap = LineCap.Round;
                g.DrawLines(rim, new PointF[] { o[6], o[0], o[1], o[2], o[3], o[4] });
            }
        }

        // Ridges from far to near, each with haze below its crest and darker than the one behind it.
        static void Ridges(Graphics g)
        {
            Ridge(g, 11, 560, 78, 9, Rgb(150, 88, 60), Rgb(196, 120, 68), 0);
            Ridge(g, 23, 606, 74, 11, Rgb(98, 62, 54), Rgb(150, 90, 60), 0);
            Ridge(g, 37, 664, 62, 12, Rgb(58, 42, 45), Rgb(92, 60, 52), 13);
            Ridge(g, 59, 728, 52, 12, Rgb(30, 27, 33), Rgb(48, 37, 41), 24);
            Ridge(g, 83, 806, 40, 10, Rgb(17, 17, 22), Rgb(20, 20, 25), 42);
        }

        // A crest of straight pieces: high at the sides and low in the middle, so the head stays in view.
        static void Ridge(Graphics g, int seed, float level, float rise, int peaks, Color crest, Color foot, float tree)
        {
            Random r = new Random(seed);
            int n = peaks * 2;
            PointF[] p = new PointF[n + 3];
            for (int i = 0; i <= n; i++)
            {
                float x = -40 + 1680f * i / n + (i == 0 || i == n ? 0 : ((float)r.NextDouble() - 0.5f) * 1680f / n * 0.7f);
                float side = Math.Abs(x - 800) / 800;
                float up = (i % 2 == 1 ? 0.55f + 0.45f * (float)r.NextDouble() : 0.25f * (float)r.NextDouble()) * rise * (0.55f + 0.95f * side);
                p[i] = new PointF(x, level - up - side * side * rise * 0.9f);
            }
            p[n + 1] = new PointF(1660, 910); p[n + 2] = new PointF(-60, 910);
            using (LinearGradientBrush b = new LinearGradientBrush(new RectangleF(-60, level - 2.4f * rise, 1720, 2.4f * rise + 130), crest, foot, 90f))
            {
                b.WrapMode = WrapMode.TileFlipXY;
                g.FillPolygon(b, p);
            }
            // The slopes turned to the light, as lighter facets below the peaks.
            for (int i = 1; i < n; i += 2)
            {
                bool left = p[i].X > 800;
                PointF low = left ? p[i - 1] : p[i + 1];
                PointF[] f = { p[i], low, new PointF((p[i].X * 2 + low.X) / 3 + (left ? -6 : 6), Math.Max(p[i].Y, low.Y) + rise * 0.35f) };
                using (SolidBrush b = new SolidBrush(Color.FromArgb(30, 255, 190, 120))) g.FillPolygon(b, f);
            }
            if (tree <= 0) return;
            using (SolidBrush b = new SolidBrush(crest))
                for (float x = -30; x < 1630; x += tree * (0.35f + 1.5f * (float)r.NextDouble() * (float)r.NextDouble()))
                {
                    int i = 0;
                    while (i < n - 1 && p[i + 1].X < x) i++;
                    float t = (x - p[i].X) / Math.Max(1f, p[i + 1].X - p[i].X), y = p[i].Y + (p[i + 1].Y - p[i].Y) * Math.Max(0f, Math.Min(1f, t));
                    float h = tree * (0.7f + 0.9f * (float)r.NextDouble()) * (0.8f + 0.5f * Math.Abs(x - 800) / 800);
                    for (int s = 0; s < 3; s++)
                    {
                        float top = y - h + s * h * 0.24f, half = h * (0.11f + 0.06f * s);
                        g.FillPolygon(b, new PointF[] { new PointF(x, top), new PointF(x + half, top + h * 0.44f), new PointF(x - half, top + h * 0.44f) });
                    }
                    g.FillRectangle(b, x - h * 0.03f, y - h * 0.2f, h * 0.06f, h * 0.26f);
                }
        }
    }
}
