// The loading screen: what the launcher shows while the shaders are translated, the pipelines are compiled and the
// title starts. A large borderless window with a picture (LoadingArt.cs) under a dark gradient, the current stage,
// its progress, and Skip and Cancel.
//
// The processor is busy with the shaders meanwhile, so drawing is made to cost next to nothing: the picture is
// scaled once, with the gradient in it (the gradient only changes with the height and the picture only drifts
// sideways, so it moves along unseen), into a few copies a fraction of a pixel apart; the text is drawn once a
// second or when it changes; and a frame is a copy of those (BitBlt, AlphaBlend) of only the part that changed.
// Nothing is drawn while minimised, and nothing moves when Windows' animation effects are off or over a remote
// desktop.
//
// Progress is what victory.exe reports. Where there is no known end the bar runs to and fro without a percentage.
// A picture or a drawing that fails never stops the preparation: LoadingArt.cs goes on to the next picture, and a
// window that cannot draw any of this (no memory) shows plain text.
//
// Report, Line and CanSkip may be called from any thread: they only leave a note the window's own timer picks up, so
// a tool that writes thousands of lines costs the window nothing.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace Foxhound
{
    static class LoadingNative
    {
        [StructLayout(LayoutKind.Sequential)]
        public struct BitmapInfo
        {
            public int Size, Width, Height;
            public short Planes, BitCount;
            public int Compression, SizeImage, XPerMeter, YPerMeter, Used, Important, Colours;
        }
        [DllImport("gdi32.dll", SetLastError = true)] public static extern IntPtr CreateDIBSection(IntPtr dc, ref BitmapInfo info, uint usage, out IntPtr bits, IntPtr section, uint offset);
        [DllImport("gdi32.dll")] public static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] public static extern IntPtr SelectObject(IntPtr dc, IntPtr what);
        [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr what);
        [DllImport("gdi32.dll")] public static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")] public static extern bool GdiFlush();
        [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr to, int x, int y, int w, int h, IntPtr from, int sx, int sy, uint how);
        [DllImport("gdi32.dll")] public static extern bool GdiAlphaBlend(IntPtr to, int x, int y, int w, int h, IntPtr from, int sx, int sy, int sw, int sh, uint blend);
        [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint what, uint p, out int value, uint how);
        [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr h, int what, ref int value, int size);

        // Windows' "Animation effects" setting (SPI_GETCLIENTAREAANIMATION); none over a remote desktop either.
        public static bool Animations()
        {
            int on;
            if (SystemInformation.TerminalServerSession) return false;
            return !SystemParametersInfo(0x1042, 0, out on, 0) || on != 0;
        }

        // Windows 11's rounded corners (older versions do not know the attribute).
        public static void Round(IntPtr window)
        {
            int round = 2;
            try { DwmSetWindowAttribute(window, 33, ref round, 4); }
            catch (Exception) { }
        }
    }

    // A picture both GDI (a device context) and GDI+ (a bitmap) can use: premultiplied 32-bit, rows top-down.
    class Surface : IDisposable
    {
        public readonly int Width, Height;
        public readonly IntPtr Bits;
        public readonly Bitmap Bitmap;
        IntPtr handle, dc, before;

        public Surface(int width, int height)
        {
            Width = width; Height = height;
            LoadingNative.BitmapInfo i = new LoadingNative.BitmapInfo();
            i.Size = 40; i.Width = width; i.Height = -height; i.Planes = 1; i.BitCount = 32;
            handle = LoadingNative.CreateDIBSection(IntPtr.Zero, ref i, 0, out Bits, IntPtr.Zero, 0);
            if (handle == IntPtr.Zero) throw new OutOfMemoryException("no room for a picture of " + width + " x " + height);
            Bitmap = new Bitmap(width, height, width * 4, PixelFormat.Format32bppPArgb, Bits);
        }

        // Made at the first use: it belongs to the thread that makes it (the window's), the picture does not.
        public IntPtr Dc
        {
            get
            {
                if (dc == IntPtr.Zero)
                {
                    dc = LoadingNative.CreateCompatibleDC(IntPtr.Zero);
                    if (dc == IntPtr.Zero) throw new OutOfMemoryException("no device context");
                    before = LoadingNative.SelectObject(dc, handle);
                }
                return dc;
            }
        }

        public void Dispose()
        {
            Bitmap.Dispose();
            if (dc != IntPtr.Zero) { LoadingNative.SelectObject(dc, before); LoadingNative.DeleteDC(dc); dc = IntPtr.Zero; }
            if (handle != IntPtr.Zero) { LoadingNative.DeleteObject(handle); handle = IntPtr.Zero; }
        }
    }

    // What the screen says.
    class LoadingState
    {
        public int Step = -1;         // one of LoadingForm's
        public string Headline = "";
        public string Count = "";     // "12,000 of 25,758 shaders"
        public string Note = "";      // what the stage means for the player
        public string Line = "";      // the tool's own last line
        public int Done = -1, Total;  // no known end: Done < 0, Total <= 0 or Done > Total
        public double Left = -1;      // seconds, when they can be told
        public double Began;          // of the window's clock, milliseconds
        public bool CanSkip;
        public string Ending;         // "Cancelling...", once asked to

        public bool Known { get { return Total > 0 && Done >= 0 && Done <= Total; } }
        public int Percent { get { return Known ? (int)(100L * Done / Total) : -1; } }
        public LoadingState Copy() { return (LoadingState)MemberwiseClone(); }
    }

    // How an action of the screen looks now.
    struct ActionLook { public bool Shown, Enabled, Hover, Focus; }

    // The screen's drawing, without a window (LoadingPreview.cs draws it into files). For one thread, but for
    // MakePicture, which only reads what never changes.
    class LoadingView : IDisposable
    {
        public static readonly Color White = Color.FromArgb(244, 245, 248);
        public static readonly Color Soft = Color.FromArgb(206, 210, 219);
        public static readonly Color Faint = Color.FromArgb(170, 175, 187);
        public static readonly Color Bright = Color.FromArgb(255, 170, 78);   // Theme.Accent, lighter: small text over a picture
        static readonly Color Deep = Color.FromArgb(11, 12, 16);

        const int Phases = 4;                  // copies of the picture, a quarter of a pixel apart
        const double DriftPeriod = 110000;     // ms, there and back
        const double FadeMs = 420, ArtMs = 900;

        public readonly int W, H;
        public readonly float U;               // pixels in a unit of the layout
        readonly string[] steps;
        readonly int firstStep;
        public bool Animate;
        public ActionLook Skip, Cancel, Minimise;
        public Rectangle SkipRect, CancelRect, MinimiseRect;
        public const string SkipText = "Skip: compile while playing";

        readonly int span, margin, panelTop, labelY, headY, barY, barH, countY, noteY, noteH, lineY;
        readonly Surface back;
        readonly Surface top;                  // the mark and the window's button
        Surface text, textBefore;              // the panel's text now, and the stage's before it while fading
        Surface[] pictures;
        double pictureAt = -1, fadeAt = -1, lastBar = -1;
        int drift;
        bool driftDrawn;
        double shown;                          // the bar's end, 0..1, following the true one
        LoadingState state = new LoadingState();
        string drawnText = "", drawnTop = "", drawnBar = "";
        readonly Dictionary<string, Font> fonts = new Dictionary<string, Font>();

        public LoadingView(int w, int h, float unit, string[] steps, int firstStep, bool animate)
        {
            W = w; H = h; U = unit; this.steps = steps; this.firstStep = firstStep; Animate = animate;
            bool narrow = W / U < 1000;
            margin = P(narrow ? 34 : 52);
            span = Math.Max(8, W * 5 / 100);
            // From the bottom up.
            lineY = H - P(narrow ? 22 : 34) - P(17);
            noteH = P(19) * (narrow ? 4 : 3);
            noteY = lineY - P(8) - noteH;
            countY = noteY - P(8) - P(30);
            barH = Math.Max(3, P(5));
            barY = countY - P(11) - barH;
            headY = barY - P(16) - P(46);
            labelY = headY - P(4) - P(20);
            panelTop = Math.Max(0, labelY - P(8));
            try
            {
                back = new Surface(W, H);
                top = new Surface(W, P(68));
                text = new Surface(W, H - panelTop);
                textBefore = new Surface(W, H - panelTop);
                using (Graphics g = Graphics.FromImage(back.Bitmap)) g.Clear(Deep);
                MinimiseRect = new Rectangle(W - P(16) - P(40), P(14), P(40), P(34));
                PlaceActions();
            }
            catch (Exception) { Dispose(); throw; }
        }

        int P(float units) { return (int)Math.Round(units * U); }

        Font F(string name, float units)
        {
            string key = name + " " + units;
            Font f;
            if (!fonts.TryGetValue(key, out f)) fonts[key] = f = new Font(name, Math.Max(6f, units * U), GraphicsUnit.Pixel);
            return f;
        }

        // The place of the panel's text (for the preview's contrast check).
        public Rectangle TextArea { get { return new Rectangle(margin, labelY, W - 2 * margin, lineY + P(17) - labelY); } }

        // ---- the picture ----

        // How dark the gradient is at a row: 0 (the picture as it is) to 1.
        float Shade(int y)
        {
            float a = 0;
            // A little at the top, behind the mark and the window's button.
            float t = 1 - y / (float)P(130);
            if (t > 0) a = 0.66f * t * t;
            // From well above the text to the bottom.
            float from = labelY - Math.Min(P(230), H * 0.25f), full = labelY - P(6);
            if (y > from)
            {
                float s = Math.Min(1f, (y - from) / (full - from));
                s = s * s * (3 - 2 * s);
                float below = Math.Max(0f, Math.Min(1f, (y - full) / Math.Max(1f, barY - full)));
                a = Math.Max(a, 0.87f * s + 0.07f * below);
            }
            return a;
        }

        // Copy `phase` of the picture: filled over the window and the room it drifts in, moved left by a fraction of
        // a pixel, the gradient in it. (Any thread.)
        public Surface MakePicture(Bitmap source, int phase)
        {
            int w = W + span + 2;
            Surface s = new Surface(w, H);
            try
            {
                using (Graphics g = Graphics.FromImage(s.Bitmap))
                using (ImageAttributes edge = new ImageAttributes())
                {
                    edge.SetWrapMode(WrapMode.TileFlipXY);
                    g.CompositingMode = CompositingMode.SourceCopy;
                    g.InterpolationMode = InterpolationMode.HighQualityBicubic;
                    g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                    float k = Math.Max(w / (float)source.Width, H / (float)source.Height);
                    float dw = source.Width * k, dh = source.Height * k;
                    // What does not fit is cut at both sides alike; of a tall picture less at the top.
                    float x = (w - dw) / 2 - phase / (float)Phases, y = (H - dh) * (dh > H * 1.3f ? 0.3f : 0.5f);
                    g.DrawImage(source, new PointF[] { new PointF(x, y), new PointF(x + dw, y), new PointF(x, y + dh) },
                        new RectangleF(0, 0, source.Width, source.Height), GraphicsUnit.Pixel, edge);
                }
                // The gradient, with a fixed grain finer than a step of brightness: without it the dark end shows bands.
                byte[] row = new byte[w * 4];
                int[] grain = new int[4096];
                Random r = new Random(7);
                for (int i = 0; i < grain.Length; i++) grain[i] = r.Next(65536);
                for (int y = 0; y < H; y++)
                {
                    IntPtr at = new IntPtr(s.Bits.ToInt64() + (long)y * w * 4);
                    Marshal.Copy(at, row, 0, row.Length);
                    int a = (int)(Shade(y) * 65536), keep = 65536 - a;
                    int db = Deep.B * a, dg = Deep.G * a, dr = Deep.R * a, n = y * 2473;
                    for (int x = 0; x < row.Length; x += 4)
                    {
                        int noise = grain[(n + x / 4 * 7 + (x >> 9) * 131) & 4095];
                        row[x] = (byte)Math.Min(255, (row[x] * keep + db + noise) >> 16);
                        row[x + 1] = (byte)Math.Min(255, (row[x + 1] * keep + dg + noise) >> 16);
                        row[x + 2] = (byte)Math.Min(255, (row[x + 2] * keep + dr + noise) >> 16);
                        row[x + 3] = 255;
                    }
                    Marshal.Copy(row, 0, at, row.Length);
                }
                return s;
            }
            catch (Exception) { s.Dispose(); throw; }
        }

        public static int Copies(bool animate) { return animate ? Phases : 1; }

        // One copy (the picture stands still until there are all) or all of them. They are this view's from now on.
        public void SetPictures(Surface[] made, double now)
        {
            if (pictures == null) pictureAt = now;
            Drop(pictures);
            pictures = made;
            driftDrawn = false;
            driftFrom = now;
        }

        double driftFrom;

        static void Drop(Surface[] all) { if (all != null) foreach (Surface s in all) if (s != null) s.Dispose(); }

        // Where the drift is, in steps of 1/Phases pixel: from the middle, slowly to and fro.
        int Drift(double now)
        {
            int middle = span / 2 * Phases;
            if (!Animate || pictures == null || pictures.Length < Phases) return middle;
            return middle + (int)Math.Round(Math.Sin((now - driftFrom) * 2 * Math.PI / DriftPeriod) * (span / 2 - 1) * Phases);
        }

        // ---- a frame ----

        // Takes the state and the time (ms); returns the parts of the window to paint anew (drawn by then).
        public List<Rectangle> Update(LoadingState next, double now)
        {
            List<Rectangle> dirty = new List<Rectangle>();
            Rectangle all = new Rectangle(0, 0, W, H), panel = new Rectangle(0, panelTop, W, H - panelTop);
            if (next.Headline != state.Headline || next.Step != state.Step)
            {
                // The old stage's text fades out, the new one's in.
                if (Animate && state.Headline.Length > 0)
                {
                    Surface s = textBefore; textBefore = text; text = s;
                    fadeAt = now;
                }
                shown = 0;
            }
            else if (!next.Known && state.Known) shown = 0;
            state = next;

            string want = TextKey(now);
            if (want != drawnText) { DrawText(now); drawnText = want; dirty.Add(panel); }
            want = Minimise.Hover + " " + Minimise.Focus;
            if (want != drawnTop) { DrawTop(); drawnTop = want; dirty.Add(new Rectangle(0, 0, W, top.Height)); }
            if (fadeAt >= 0) { if (now - fadeAt >= FadeMs) fadeAt = -1; dirty.Add(panel); }

            // The bar's end goes to the true one smoothly and never past it.
            double to = state.Known ? state.Done / (double)state.Total : 0;
            double passed = lastBar < 0 ? 0 : Math.Min(500, now - lastBar);
            lastBar = now;
            if (!Animate || to < shown) shown = to;
            else shown += (to - shown) * (1 - Math.Exp(-passed / 380));
            if ((to - shown) * W < 0.3) shown = to;
            want = state.Known ? "k" + (int)(shown * W * 4) : Animate ? "r" + (long)now : "s";
            if (want != drawnBar) { drawnBar = want; dirty.Add(BarRect()); }

            int to_ = Drift(now);
            if (to_ != drift || !driftDrawn || Appearing(now))
            {
                drift = to_; driftDrawn = true;
                dirty.Clear();
                dirty.Add(all);
            }
            foreach (Rectangle r in dirty) Compose(r, now);
            return dirty;
        }

        bool Appearing(double now) { return Animate && pictures != null && now - pictureAt < ArtMs + 120; }

        // Whether something moves fast enough to want the short interval.
        public bool Moving(double now)
        {
            return Animate && (!state.Known || fadeAt >= 0 || Appearing(now) || state.Done / (double)state.Total - shown > 0);
        }

        Rectangle BarRect() { return new Rectangle(margin - P(8), barY - P(8), W - 2 * margin + P(16), barH + P(16)); }

        static uint Blend(double alpha, bool perPixel) { return (uint)Math.Max(0, Math.Min(255, (int)Math.Round(alpha * 255))) << 16 | (perPixel ? 0x01000000u : 0u); }

        void Compose(Rectangle r, double now)
        {
            r.Intersect(new Rectangle(0, 0, W, H));
            if (r.IsEmpty) return;
            double there = pictures == null ? 0 : Animate ? Math.Min(1, (now - pictureAt) / ArtMs) : 1;
            if (there < 1)
            {
                LoadingNative.GdiFlush();
                using (Graphics g = Graphics.FromImage(back.Bitmap))
                using (SolidBrush b = new SolidBrush(Deep)) g.FillRectangle(b, r);
            }
            if (pictures != null)
            {
                Surface p = pictures[pictures.Length < Phases ? 0 : drift % Phases];
                int x = drift / Phases + r.X;
                there = there * there * (3 - 2 * there);
                if (there < 1) LoadingNative.GdiAlphaBlend(back.Dc, r.X, r.Y, r.Width, r.Height, p.Dc, x, r.Y, r.Width, r.Height, Blend(there, false));
                else LoadingNative.BitBlt(back.Dc, r.X, r.Y, r.Width, r.Height, p.Dc, x, r.Y, 0x00CC0020);
            }
            Lay(top, 0, r, 1);
            double t = fadeAt < 0 ? 1 : Math.Min(1, (now - fadeAt) / FadeMs);
            if (t < 1) Lay(textBefore, panelTop, r, Math.Max(0, 1 - 1.8 * t));
            Lay(text, panelTop, r, t < 1 ? Math.Max(0, (t - 0.3) / 0.7) : 1);
            if (r.IntersectsWith(BarRect())) DrawBar(r, now);
        }

        void Lay(Surface s, int y, Rectangle r, double alpha)
        {
            Rectangle c = Rectangle.Intersect(r, new Rectangle(0, y, s.Width, s.Height));
            if (c.IsEmpty || alpha <= 0) return;
            LoadingNative.GdiAlphaBlend(back.Dc, c.X, c.Y, c.Width, c.Height, s.Dc, c.X, c.Y - y, c.Width, c.Height, Blend(alpha, true));
        }

        // The finished part `from` of the window to a device context, at (x, y).
        public void Paint(IntPtr dc, int x, int y, Rectangle from)
        {
            LoadingNative.GdiFlush();
            LoadingNative.BitBlt(dc, x, y, from.Width, from.Height, back.Dc, from.X, from.Y, 0x00CC0020);
        }

        // The finished window (for the preview).
        public Bitmap Finished() { LoadingNative.GdiFlush(); return back.Bitmap; }

        // ---- the bar ----

        static GraphicsPath Pill(float x, float y, float w, float h)
        {
            GraphicsPath p = new GraphicsPath();
            float d = Math.Min(h, w);
            p.AddArc(x, y, d, h, 90, 180);
            p.AddArc(x + w - d, y, d, h, 270, 180);
            p.CloseFigure();
            return p;
        }

        void DrawBar(Rectangle clip, double now)
        {
            LoadingNative.GdiFlush();
            using (Graphics g = Graphics.FromImage(back.Bitmap))
            {
                g.SetClip(clip);
                g.SmoothingMode = SmoothingMode.AntiAlias;
                g.PixelOffsetMode = PixelOffsetMode.HighQuality;
                float x = margin, y = barY, w = W - 2 * margin, h = barH;
                using (GraphicsPath p = Pill(x, y, w, h))
                using (SolidBrush b = new SolidBrush(Color.FromArgb(62, 255, 255, 255))) g.FillPath(b, p);
                if (state.Known)
                {
                    float end = (float)(w * shown);
                    if (end < 0.5f) return;
                    end = Math.Max(h, end);
                    using (GraphicsPath p = Pill(x, y, end, h))
                    using (LinearGradientBrush b = new LinearGradientBrush(new RectangleF(x - 1, y, end + 2, h), Theme.Accent, Color.FromArgb(255, 190, 104), 0f)) g.FillPath(b, p);
                    // A soft light at the end, where it grows.
                    if (shown < 1)
                        using (GraphicsPath p = new GraphicsPath())
                        {
                            float rad = 6 * U + h / 2f, cx = x + end - h / 2f, cy = y + h / 2f;
                            p.AddEllipse(cx - rad, cy - rad, 2 * rad, 2 * rad);
                            using (PathGradientBrush b = new PathGradientBrush(p))
                            {
                                b.CenterColor = Color.FromArgb(130, 255, 186, 100);
                                b.SurroundColors = new Color[] { Color.FromArgb(0, 255, 170, 80) };
                                g.FillPath(b, p);
                            }
                        }
                }
                else if (Animate)
                {
                    // No known end: a light runs to and fro.
                    float part = w * 0.24f, at = (float)(0.5 - 0.5 * Math.Cos(now * 2 * Math.PI / 4200)) * (w - part);
                    using (GraphicsPath p = Pill(x + at, y, part, h))
                    using (LinearGradientBrush b = new LinearGradientBrush(new RectangleF(x + at - 1, y, part + 2, h), Color.Black, Color.Black, 0f))
                    {
                        ColorBlend c = new ColorBlend();
                        c.Positions = new float[] { 0f, 0.5f, 1f };
                        c.Colors = new Color[] { Color.FromArgb(0, Theme.Accent), Color.FromArgb(255, 255, 176, 88), Color.FromArgb(0, Theme.Accent) };
                        b.InterpolationColors = c;
                        g.FillPath(b, p);
                    }
                }
                else
                    // Nothing may move: even dashes over the whole bar, which do not look like an amount.
                    using (SolidBrush b = new SolidBrush(Color.FromArgb(190, Theme.Accent)))
                        for (float d = 0; d + 14 * U <= w; d += 28 * U)
                            using (GraphicsPath p = Pill(x + d, y, 14 * U, h)) g.FillPath(b, p);
            }
        }

        // ---- text ----

        public static string Clock(double seconds)
        {
            int s = (int)Math.Max(0, seconds);
            return s >= 3600 ? string.Format("{0}:{1:00}:{2:00}", s / 3600, s / 60 % 60, s % 60) : string.Format("{0}:{1:00}", s / 60, s % 60);
        }

        public static string LeftText(double left)
        {
            if (left < 0 || double.IsNaN(left) || double.IsInfinity(left)) return "";
            if (left >= 5400) return string.Format("about {0:0.#} hours left", left / 3600);
            if (left >= 90) return string.Format("about {0:0} minutes left", left / 60);
            if (left >= 50) return "about a minute left";
            return string.Format("about {0:0} seconds left", Math.Max(5, Math.Ceiling(left / 5) * 5));
        }

        // The line below the bar. `less`: 0 all of it; 1 closer together; 2 without the percentage, which the bar shows.
        string CountText(double now, int less)
        {
            if (state.Ending != null) return state.Ending;
            List<string> parts = new List<string>();
            if (state.Percent >= 0 && less < 2) parts.Add(state.Percent + " %");
            if (state.Count.Length > 0) parts.Add(state.Count);
            parts.Add(Clock((now - state.Began) / 1000) + " elapsed");
            string left = LeftText(state.Left);
            if (left.Length > 0) parts.Add(left);
            return string.Join(less == 0 ? "   ·   " : "  ·  ", parts.ToArray());
        }

        // Everything the panel's text is drawn from: it is drawn anew when this changes.
        string TextKey(double now)
        {
            return string.Join("\u0001", new string[] { state.Step.ToString(), state.Headline, CountText(now, 0), state.Note, state.Line,
                Skip.Shown + " " + Skip.Enabled + Skip.Hover + Skip.Focus, Cancel.Shown + " " + Cancel.Enabled + Cancel.Hover + Cancel.Focus });
        }

        Font ActionFont { get { return F("Segoe UI Semibold", 14.5f); } }

        void PlaceActions()
        {
            using (Graphics g = Graphics.FromImage(text.Bitmap))
            {
                int pad = P(10), h = P(32), y = countY - P(1);
                int cw = (int)Math.Ceiling(Measure(g, "Cancel", ActionFont)) + 2 * pad;
                CancelRect = new Rectangle(W - margin + pad - cw, y, cw, h);
                int sw = (int)Math.Ceiling(Measure(g, SkipText, ActionFont)) + 2 * pad + P(14);
                SkipRect = new Rectangle(CancelRect.X - P(12) - sw, y, sw, h);
            }
        }

        static float Measure(Graphics g, string s, Font f) { return g.MeasureString(s, f, new PointF(0, 0), StringFormat.GenericTypographic).Width; }

        static void Write(Graphics g, string s, Font f, Color c, RectangleF box, bool wrap)
        {
            using (StringFormat how = new StringFormat(StringFormat.GenericTypographic))
            using (SolidBrush b = new SolidBrush(c))
            {
                how.Trimming = wrap ? StringTrimming.EllipsisWord : StringTrimming.EllipsisCharacter;
                how.FormatFlags = wrap ? StringFormatFlags.LineLimit : StringFormatFlags.LineLimit | StringFormatFlags.NoWrap;
                g.DrawString(s, f, b, box, how);
            }
        }

        // Capitals with room between them; returns the width. `draw` false: only measures.
        static float Spaced(Graphics g, string s, Font f, Color c, float x, float y, float gap, bool draw)
        {
            float at = x;
            using (SolidBrush b = new SolidBrush(c))
                foreach (char ch in s)
                {
                    string one = ch.ToString();
                    if (draw && ch != ' ') g.DrawString(one, f, b, at, y, StringFormat.GenericTypographic);
                    at += (ch == ' ' ? f.Size * 0.3f : Measure(g, one, f)) + gap;
                }
            return at - gap - x;
        }

        static void Ready(Graphics g)
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.HighQuality;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
        }

        void DrawText(double now)
        {
            LoadingNative.GdiFlush();
            using (Graphics g = Graphics.FromImage(text.Bitmap))
            {
                g.Clear(Color.Transparent);
                g.TranslateTransform(0, -panelTop);
                Ready(g);
                int w = W - 2 * margin;

                // The steps, at the right: done ones with a tick, the current one lit, the others faint.
                Font small = F("Segoe UI Semibold", 12.5f);
                float gap = 1.3f * U, between = 26 * U, sign = 17 * U, all = 0;
                for (int i = 0; i < steps.Length; i++) all += sign + Spaced(g, steps[i], small, White, 0, 0, gap, false) + (i > 0 ? between : 0);
                float at = W - margin - all, stepsLeft = at;
                for (int i = 0; i < steps.Length; i++)
                {
                    int step = firstStep + i;
                    bool done = step < state.Step, current = step == state.Step;
                    float cy = labelY + 9.2f * U;
                    if (done)
                        using (Pen p = RoundPen(Bright, 1.8f * U))
                            g.DrawLines(p, new PointF[] { new PointF(at + 1 * U, cy), new PointF(at + 4 * U, cy + 3.2f * U), new PointF(at + 9.6f * U, cy - 3.6f * U) });
                    else if (current)
                    {
                        using (SolidBrush b = new SolidBrush(Color.FromArgb(70, Bright))) g.FillEllipse(b, at, cy - 5.5f * U, 11 * U, 11 * U);
                        using (SolidBrush b = new SolidBrush(Bright)) g.FillEllipse(b, at + 2.5f * U, cy - 3 * U, 6 * U, 6 * U);
                    }
                    else using (Pen p = new Pen(Faint, 1.3f * U)) g.DrawEllipse(p, at + 2.5f * U, cy - 3 * U, 6 * U, 6 * U);
                    at += sign;
                    at += Spaced(g, steps[i], small, current ? White : done ? Soft : Faint, at, labelY, gap, true) + between;
                }

                // The small label, if it has room beside them.
                string label = state.Step == LoadingForm.Starting ? "ALMOST THERE" : "GETTING READY";
                if (margin + Spaced(g, label, small, Bright, 0, 0, gap, false) + 24 * U < stepsLeft) Spaced(g, label, small, Bright, margin, labelY, gap, true);

                // The headline; a long one is set smaller before it is cut.
                float size = 36;
                while (size > 22 && Measure(g, state.Headline, F("Segoe UI Semibold", size)) > w) size -= 2;
                Font head = F("Segoe UI Semibold", size);
                float lineH = head.GetHeight(g);
                RectangleF box = new RectangleF(margin - 1.5f * U, headY + 48 * U - lineH, w, lineH + 4 * U);
                g.TextRenderingHint = TextRenderingHint.AntiAlias;
                Write(g, state.Headline, head, Color.FromArgb(120, 0, 0, 0), new RectangleF(box.X, box.Y + 1.5f * U, box.Width, box.Height), false);
                Write(g, state.Headline, head, White, box, false);
                g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;

                // Count, elapsed, left; the actions beside them.
                int right = Skip.Shown ? SkipRect.X : CancelRect.X;
                Font count = F("Segoe UI", 15.5f);
                RectangleF place = new RectangleF(margin, countY + 4 * U, right - 14 * U - margin, 26 * U);
                int less = 0;
                while (less < 2 && Measure(g, CountText(now, less), count) > place.Width) less++;
                Write(g, CountText(now, less), count, White, place, false);
                DrawAction(g, Skip, SkipRect, SkipText, true);
                DrawAction(g, Cancel, CancelRect, "Cancel", false);

                // The note, and the tool's own line right below what it takes up.
                Font body = F("Segoe UI", 13.5f);
                SizeF room = new SizeF(Math.Min(w, 1020 * U), noteH + 2 * U);
                Write(g, state.Note, body, Soft, new RectangleF(new PointF(margin, noteY), room), true);
                float used = state.Note.Length == 0 ? 0 : Math.Min(noteH, g.MeasureString(state.Note, body, room, StringFormat.GenericTypographic).Height);
                Write(g, state.Line, F("Consolas", 11.5f), Faint, new RectangleF(margin, noteY + used + (used > 0 ? 8 * U : 0), w, 17 * U), false);
            }
        }

        static Pen RoundPen(Color c, float width)
        {
            Pen p = new Pen(c, width);
            p.StartCap = LineCap.Round; p.EndCap = LineCap.Round; p.LineJoin = LineJoin.Round;
            return p;
        }

        // The lit ground of an action the mouse is on or that has the focus (with a ring).
        void DrawGround(Graphics g, ActionLook a, Rectangle r)
        {
            if (!a.Enabled || !a.Hover && !a.Focus) return;
            using (GraphicsPath p = Rounded(new RectangleF(r.X + 1, r.Y + 1, r.Width - 2, r.Height - 2), 6 * U))
            {
                using (SolidBrush b = new SolidBrush(Color.FromArgb(a.Hover ? 40 : 18, 255, 255, 255))) g.FillPath(b, p);
                if (a.Focus) using (Pen pen = new Pen(Bright, Math.Max(1.5f, 2 * U))) g.DrawPath(pen, p);
            }
        }

        void DrawAction(Graphics g, ActionLook a, Rectangle r, string caption, bool main)
        {
            if (!a.Shown) return;
            DrawGround(g, a, r);
            Color c = !a.Enabled ? Color.FromArgb(120, Faint) : a.Hover || a.Focus ? Color.White : main ? Bright : Soft;
            float h = ActionFont.GetHeight(g);
            Write(g, caption, ActionFont, c, new RectangleF(r.X + P(10), r.Y + (r.Height - h) / 2 - 0.5f * U, r.Width, h + 4 * U), false);
            if (!main) return;
            float tx = r.Right - P(10) - 5 * U, ty = r.Y + r.Height / 2f + 1 * U;
            using (Pen p = RoundPen(c, 1.8f * U)) g.DrawLines(p, new PointF[] { new PointF(tx, ty - 4 * U), new PointF(tx + 4 * U, ty), new PointF(tx, ty + 4 * U) });
        }

        static GraphicsPath Rounded(RectangleF r, float radius)
        {
            GraphicsPath p = new GraphicsPath();
            float d = 2 * radius;
            p.AddArc(r.X, r.Y, d, d, 180, 90); p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90); p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
            p.CloseFigure();
            return p;
        }

        void DrawTop()
        {
            LoadingNative.GdiFlush();
            using (Graphics g = Graphics.FromImage(top.Bitmap))
            {
                g.Clear(Color.Transparent);
                Ready(g);
                int size = P(24), y = P(20);
                byte[] px = Mark.Pixels(size);
                GCHandle pin = GCHandle.Alloc(px, GCHandleType.Pinned);
                try
                {
                    using (Bitmap mark = new Bitmap(size, size, size * 4, PixelFormat.Format32bppArgb, pin.AddrOfPinnedObject()))
                        g.DrawImage(mark, new Rectangle(margin, y, size, size), 0, 0, size, size, GraphicsUnit.Pixel);
                }
                finally { pin.Free(); }
                Font f = ActionFont;
                Write(g, "Foxhound", f, White, new RectangleF(margin + size + 9 * U, y + (size - f.GetHeight(g)) / 2 - 0.5f * U, 200 * U, f.GetHeight(g) + 4 * U), false);
                if (!Minimise.Shown) return;
                DrawGround(g, Minimise, MinimiseRect);
                float mx = MinimiseRect.X + MinimiseRect.Width / 2f, my = MinimiseRect.Y + MinimiseRect.Height / 2f;
                using (Pen p = new Pen(White, Math.Max(1f, 1.6f * U))) g.DrawLine(p, mx - 6 * U, my, mx + 6 * U, my);
            }
        }

        public void Dispose()
        {
            Drop(pictures); pictures = null;
            Drop(new Surface[] { back, top, text, textBefore });
            foreach (Font f in fonts.Values) f.Dispose();
            fonts.Clear();
        }
    }

    class LoadingForm : Form
    {
        // A button of the screen: a real one, for the keyboard, the focus and screen readers. The view draws how it
        // looks, and it shows the window's finished picture at its place.
        class ScreenButton : Button
        {
            readonly LoadingForm owner;
            public bool Over;
            public ScreenButton(LoadingForm owner, string name)
            {
                this.owner = owner;
                SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.Opaque, true);
                Text = name; AccessibleName = name; AccessibleRole = AccessibleRole.PushButton;
                Cursor = Cursors.Hand;
            }
            protected override void OnMouseEnter(EventArgs e) { Over = true; base.OnMouseEnter(e); owner.Frame(); }
            protected override void OnMouseLeave(EventArgs e) { Over = false; base.OnMouseLeave(e); owner.Frame(); }
            protected override void OnGotFocus(EventArgs e) { base.OnGotFocus(e); owner.Frame(); }
            protected override void OnLostFocus(EventArgs e) { base.OnLostFocus(e); owner.Frame(); }
            protected override void OnPaint(PaintEventArgs e)
            {
                if (owner.PaintPart(e, Bounds)) return;
                e.Graphics.Clear(Theme.Panel);
                TextRenderer.DrawText(e.Graphics, Text, Theme.Body, ClientRectangle, Enabled ? Theme.Text : Theme.Dim);
                if (Focused) ControlPaint.DrawFocusRectangle(e.Graphics, ClientRectangle);
            }
        }

        // Holds the focus at first and after Skip, so that a key pressed by habit does not end the preparation. Its
        // name is the stage, for screen readers.
        class StatusPart : Control
        {
            readonly LoadingForm owner;
            public StatusPart(LoadingForm owner)
            {
                this.owner = owner;
                SetStyle(ControlStyles.Selectable | ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.Opaque, true);
                TabStop = false; Size = new Size(1, 1); AccessibleRole = AccessibleRole.StatusBar;
            }
            protected override void OnPaint(PaintEventArgs e) { owner.PaintPart(e, Bounds); }
        }

        public event Action Cancelled, Skipped;

        // The steps in their order; Report names them by these numbers.
        public const int Runtime = 0, Shaders = 1, Pipelines = 2, Starting = 3;
        static readonly string[] Names = { "DIRECT3D 12", "SHADERS", "PIPELINES", "START" };

        readonly object gate = new object();
        readonly LoadingState next = new LoadingState();   // (under gate) the newest report
        Surface[] made;                           // (under gate) pictures the window has not taken yet
        bool closed;                              // (under gate)
        readonly Stopwatch clock = Stopwatch.StartNew();
        readonly System.Windows.Forms.Timer timer = new System.Windows.Forms.Timer();
        LoadingView view;                         // null: the plain window
        LoadingState now = new LoadingState();
        readonly ScreenButton skip, cancel, minimise;
        readonly StatusPart status;
        bool inFrame;
        string ending;
        readonly string ownPicture, gameFolder;
        public string PictureSource = "";         // "own", "splash" or "drawn", once known

        // `area`: where it appears (a screen's work area). `runtimeFirst`: the Direct3D 12 runtime is fetched first.
        // `starts`: the title is started at the end (not for --prepare).
        public LoadingForm(Rectangle area, string ownPicture, string gameFolder, bool runtimeFirst, bool starts)
        {
            this.ownPicture = ownPicture; this.gameFolder = gameFolder;
            Text = "Foxhound";
            Icon = Mark.Icon;
            FormBorderStyle = FormBorderStyle.None;
            MaximizeBox = false;
            StartPosition = FormStartPosition.Manual;
            AutoScaleMode = AutoScaleMode.None;
            BackColor = Theme.Back;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint | ControlStyles.Opaque, true);
            float unit;
            Size size = Fit(area.Size, Scaling.Dpi / 96f, out unit);
            Bounds = new Rectangle(area.X + (area.Width - size.Width) / 2, area.Y + (area.Height - size.Height) / 2, size.Width, size.Height);

            skip = new ScreenButton(this, LoadingView.SkipText);
            cancel = new ScreenButton(this, "Cancel");
            minimise = new ScreenButton(this, "Minimise");
            status = new StatusPart(this);
            skip.Visible = false;
            skip.TabIndex = 0; cancel.TabIndex = 1; minimise.TabIndex = 2;
            skip.Click += delegate
            {
                ActiveControl = status;
                skip.Enabled = false;
                Frame();
                if (Skipped != null) Skipped();
            };
            cancel.Click += delegate { AskCancel(); };
            minimise.Click += delegate { ActiveControl = status; WindowState = FormWindowState.Minimized; };
            try
            {
                view = new LoadingView(size.Width, size.Height, unit, Steps(runtimeFirst, starts), runtimeFirst ? Runtime : Shaders, LoadingNative.Animations());
                view.Minimise.Shown = true;
                skip.Bounds = view.SkipRect; cancel.Bounds = view.CancelRect; minimise.Bounds = view.MinimiseRect;
            }
            catch (Exception)
            {
                view = null;
                int k = Math.Max(1, (int)Math.Round(Scaling.Dpi / 96f));
                cancel.Bounds = new Rectangle(size.Width - 130 * k, size.Height - 60 * k, 100 * k, 34 * k);
                skip.Bounds = new Rectangle(size.Width - 370 * k, size.Height - 60 * k, 230 * k, 34 * k);
                minimise.Bounds = new Rectangle(size.Width - 130 * k, 20 * k, 100 * k, 30 * k);
            }
            Controls.AddRange(new Control[] { status, skip, cancel, minimise });
            ActiveControl = status;
            timer.Interval = 33;
            timer.Tick += delegate { Frame(); };
        }

        public static string[] Steps(bool runtimeFirst, bool starts)
        {
            List<string> s = new List<string>();
            for (int i = runtimeFirst ? Runtime : Shaders; i <= (starts ? Starting : Pipelines); i++) s.Add(Names[i]);
            return s.ToArray();
        }

        // The window for a work area: 16:9, four fifths of it, never so small that the text (which follows the
        // display's scaling) has no room. `unit`: the pixels of one unit of the layout.
        public static Size Fit(Size area, float dpiScale, out float unit)
        {
            double most = Math.Min(area.Width * 0.96, area.Height * 0.96 * 16 / 9);
            double w = Math.Min(area.Width * 0.8, area.Height * 0.84 * 16 / 9);
            w = Math.Max(w, Math.Min(1120 * dpiScale, most));
            int width = Math.Max(480, (int)Math.Round(w)), height = width * 9 / 16;
            unit = (float)Math.Max(dpiScale, width / 1500.0);
            unit = Math.Max(0.6f, Math.Min(unit, width / 860f));
            return new Size(width, height);
        }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams p = base.CreateParams;
                p.Style |= 0x00020000 | 0x00080000;   // WS_MINIMIZEBOX, WS_SYSMENU: minimised and restored from the taskbar
                p.ClassStyle |= 0x00020000;           // CS_DROPSHADOW
                return p;
            }
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            LoadingNative.Round(Handle);
        }

        protected override void OnShown(EventArgs e)
        {
            base.OnShown(e);
            ActiveControl = status;
            Frame();
            timer.Start();
            LoadingView v = view;
            if (v == null) return;
            Thread t = new Thread(delegate() { FindPicture(v); });
            t.IsBackground = true;
            t.Priority = ThreadPriority.BelowNormal;
            t.Start();
        }

        // (Its own thread.) The picture found, read and scaled; the window shows without it until then.
        void FindPicture(LoadingView v)
        {
            try
            {
                using (Bitmap picture = LoadingArt.Choose(ownPicture, gameFolder, new Size(v.W, v.H), out PictureSource))
                {
                    if (!Hand(new Surface[] { v.MakePicture(picture, 0) })) return;
                    int n = LoadingView.Copies(v.Animate);
                    if (n == 1) return;
                    Surface[] all = new Surface[n];
                    try { for (int i = 0; i < n; i++) all[i] = v.MakePicture(picture, i); }
                    catch (Exception) { foreach (Surface s in all) if (s != null) s.Dispose(); throw; }
                    Hand(all);
                }
            }
            catch (Exception) { }   // (no memory: the dark background or the still picture stays)
        }

        // Gives the window pictures to take at its next frame; false: it is closed.
        bool Hand(Surface[] pictures)
        {
            Surface[] old;
            bool taken;
            lock (gate)
            {
                taken = !closed;
                old = taken ? made : pictures;
                if (taken) made = pictures;
            }
            if (old != null) foreach (Surface s in old) s.Dispose();
            return taken;
        }

        // ---- what is shown (any thread) ----

        // done < 0 or total <= 0: no known end. left < 0: not to be told.
        public void Report(int step, string headline, string count, string note, int done, int total, double left)
        {
            double at = clock.Elapsed.TotalMilliseconds;
            lock (gate)
            {
                if (next.Step != step || next.Headline != headline) { next.Began = at; next.Line = ""; }
                next.Step = step; next.Headline = headline; next.Count = count; next.Note = note.Trim();
                next.Done = done; next.Total = total; next.Left = left;
            }
        }

        // The tool's own last line, for the small line at the bottom.
        public void Line(string line)
        {
            if (string.IsNullOrEmpty(line)) return;
            if (line.Length > 240) line = line.Substring(0, 240);
            StringBuilder b = null;
            for (int i = 0; i < line.Length; i++)
                if (char.IsControl(line[i])) { if (b == null) b = new StringBuilder(line); b[i] = ' '; }
            lock (gate) next.Line = b == null ? line : b.ToString();
        }

        // The pipelines can be left to the run (it compiles what is missing while playing).
        public void CanSkip(bool can) { lock (gate) next.CanSkip = can; }

        // ---- the window's own thread ----

        void AskCancel()
        {
            if (ending != null) return;
            ending = "Cancelling...";
            ActiveControl = status;
            cancel.Enabled = false; skip.Enabled = false;
            Frame();
            if (Cancelled != null) Cancelled();
        }

        void Frame()
        {
            if (inFrame || IsDisposed || !IsHandleCreated) return;
            inFrame = true;
            try { DrawFrame(); }
            catch (Exception)
            {
                // Drawing failed: the plain window, and the preparation goes on.
                LoadingView v = view;
                view = null;
                if (v != null) try { v.Dispose(); } catch (Exception) { }
                timer.Interval = 500;
                Invalidate(true);
            }
            finally { inFrame = false; }
        }

        void DrawFrame()
        {
            Surface[] taken;
            lock (gate)
            {
                now = next.Copy();
                taken = made; made = null;
            }
            now.Ending = ending;
            double t = clock.Elapsed.TotalMilliseconds;
            if (skip.Visible != now.CanSkip)
            {
                if (!now.CanSkip && skip.Focused) ActiveControl = status;
                skip.Visible = now.CanSkip;
            }
            string title = now.Percent >= 0 ? now.Percent + " % - Foxhound" : now.Headline.Length > 0 ? "Foxhound: " + now.Headline : "Foxhound";
            if (Text != title)
            {
                Text = title;
                status.Text = status.AccessibleName = now.Headline + (now.Percent >= 0 ? ", " + now.Percent + " %" : "");
            }
            if (view == null)
            {
                if (taken != null) foreach (Surface s in taken) s.Dispose();
                timer.Interval = 500;
                Invalidate(true);
                return;
            }
            if (taken != null) view.SetPictures(taken, t);
            // Minimised: only the title on the taskbar is kept.
            if (WindowState == FormWindowState.Minimized) { timer.Interval = 1000; return; }
            view.Skip = Look(skip, now.CanSkip);
            view.Cancel = Look(cancel, true);
            view.Minimise = Look(minimise, true);
            foreach (Rectangle r in view.Update(now, t))
            {
                Invalidate(r, false);
                foreach (Control c in Controls) if (c.Visible && c.Bounds.IntersectsWith(r)) c.Invalidate();
            }
            // Short steps only while something moves quickly; the picture's drift needs some 8 a second.
            int wanted = !view.Animate ? 250 : view.Moving(t) ? 33 : 100;
            if (timer.Interval != wanted) timer.Interval = wanted;
        }

        static ActionLook Look(ScreenButton b, bool shown)
        {
            ActionLook a = new ActionLook();
            a.Shown = shown; a.Enabled = b.Enabled; a.Hover = b.Over && b.Enabled; a.Focus = b.Focused;
            return a;
        }

        // The part of the finished picture at `at` painted at the control's origin; false: there is none.
        bool PaintPart(PaintEventArgs e, Rectangle at)
        {
            if (view == null) return false;
            Rectangle c = e.ClipRectangle;
            IntPtr dc = e.Graphics.GetHdc();
            try { view.Paint(dc, c.X, c.Y, new Rectangle(at.X + c.X, at.Y + c.Y, c.Width, c.Height)); }
            finally { e.Graphics.ReleaseHdc(dc); }
            return true;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            if (PaintPart(e, ClientRectangle)) return;
            e.Graphics.Clear(Theme.Back);
            Rectangle r = new Rectangle(32, 32, ClientSize.Width - 64, ClientSize.Height - 120);
            TextRenderer.DrawText(e.Graphics, now.Headline, Theme.Head, r, Theme.Text, TextFormatFlags.WordBreak);
            r.Y += 60; r.Height -= 60;
            TextRenderer.DrawText(e.Graphics, (ending ?? (now.Percent >= 0 ? now.Percent + " %, " : "") + now.Count) + "\n\n" + now.Note, Theme.Body, r, Theme.Dim, TextFormatFlags.WordBreak);
        }

        protected override void WndProc(ref Message m)
        {
            // Closed by the player (Alt+F4, the taskbar): the same as Cancel. The launcher's own Close() sends no such command.
            if (m.Msg == 0x0112 && (m.WParam.ToInt64() & 0xFFF0) == 0xF060) { AskCancel(); return; }
            base.WndProc(ref m);
            // Dragged by any part that is not a button.
            if (m.Msg == 0x0084 && m.Result == (IntPtr)1) m.Result = (IntPtr)2;
            // Windows' animation setting changed.
            if (m.Msg == 0x001A && view != null) view.Animate = LoadingNative.Animations();
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            // (Back from the taskbar.)
            if (timer != null && timer.Enabled && WindowState != FormWindowState.Minimized) { timer.Interval = 33; Invalidate(true); }
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                timer.Dispose();
                Surface[] left;
                lock (gate) { closed = true; left = made; made = null; }
                if (left != null) foreach (Surface s in left) s.Dispose();
                if (view != null) { view.Dispose(); view = null; }
            }
            base.Dispose(disposing);
        }
    }
}
