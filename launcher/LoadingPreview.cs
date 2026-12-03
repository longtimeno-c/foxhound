// The loading screen without the game and without its shader tools: checks, pictures of every stage with made-up
// progress, and the real window playing through them. Built and run by scripts\test-launcher.ps1; not part of
// Foxhound.exe. The pictures stand in for a player's own and for a game folder's: all of them are drawn here.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace Foxhound
{
    static class LoadingPreview
    {
        [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint how);

        // ---- pictures made here ----

        // A very bright, busy picture: the worst case for the text over it.
        static Bitmap BrightPicture(int w, int h)
        {
            Bitmap b = new Bitmap(w, h, PixelFormat.Format24bppRgb);
            Random r = new Random(5);
            Color[] colours = { Color.White, Color.FromArgb(255, 240, 170), Color.FromArgb(120, 220, 210), Color.FromArgb(255, 190, 180), Color.FromArgb(40, 120, 190) };
            using (Graphics g = Graphics.FromImage(b))
            {
                g.SmoothingMode = SmoothingMode.AntiAlias;
                using (LinearGradientBrush s = new LinearGradientBrush(new Rectangle(0, 0, w, h), Color.FromArgb(150, 215, 250), Color.White, 90f)) g.FillRectangle(s, 0, 0, w, h);
                for (int i = 0; i < 260; i++)
                {
                    float d = h * (0.02f + 0.12f * (float)r.NextDouble());
                    using (SolidBrush s = new SolidBrush(Color.FromArgb(200, colours[r.Next(5)])))
                        g.FillEllipse(s, (float)r.NextDouble() * w - d / 2, h * (0.3f + 0.75f * (float)r.NextDouble()) - d / 2, d, d);
                }
            }
            return b;
        }

        // Stands in for a title's splash picture: words in the middle of a picture with hard shapes.
        static Bitmap SplashPicture(int w, int h)
        {
            Bitmap b = new Bitmap(w, h, PixelFormat.Format24bppRgb);
            using (Graphics g = Graphics.FromImage(b))
            {
                g.SmoothingMode = SmoothingMode.AntiAlias;
                g.Clear(Color.FromArgb(14, 40, 52));
                for (int i = 0; i < 11; i++)
                    using (SolidBrush s = new SolidBrush(Color.FromArgb(20 + 10 * i, 90 + 14 * i, 110 + 9 * i)))
                        g.FillPolygon(s, new Point[] { new Point(w * i / 9, 0), new Point(w * (i + 1) / 9, 0), new Point(w * (i + 1) / 9 - w / 6, h), new Point(w * i / 9 - w / 6, h) });
                using (Font f = new Font("Segoe UI Semibold", h / 11f, GraphicsUnit.Pixel))
                using (StringFormat m = new StringFormat())
                {
                    m.Alignment = StringAlignment.Center; m.LineAlignment = StringAlignment.Center;
                    g.DrawString("The game folder's\nown splash picture", f, Brushes.White, new RectangleF(0, 0, w, h * 0.86f), m);
                }
            }
            return b;
        }

        static string MadeUpGame(string folder, string splash, string config)
        {
            Directory.CreateDirectory(folder);
            if (splash != null) using (Bitmap b = SplashPicture(1920, 1080)) b.Save(Path.Combine(folder, splash), ImageFormat.Png);
            Configure(folder, config);
            return folder;
        }

        static void Configure(string folder, string config) { File.WriteAllText(Path.Combine(folder, "MicrosoftGame.Config"), config, new UTF8Encoding(true)); }

        static string Config(string splash)
        {
            return "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Game configVersion=\"1\"><ShellVisuals DefaultDisplayName=\"Made up\" SplashScreenImage=\"" + splash + "\" /></Game>";
        }

        static byte[] Bytes(Bitmap b, ImageFormat f) { using (MemoryStream m = new MemoryStream()) { b.Save(m, f); return m.ToArray(); } }

        static string Scratch() { return Path.Combine(Path.GetTempPath(), "foxhound-loading-" + Guid.NewGuid().ToString("N")); }

        static void Clean(string folder) { try { if (Directory.Exists(folder)) Directory.Delete(folder, true); } catch (IOException) { } }

        // ---- checks ----

        public static void Checks(Action<object, object, string> same)
        {
            string root = Scratch();
            try
            {
                Names(same);
                Folders(same, root);
                Files(same, root);
                Words(same);
                Contrast(same);
            }
            finally { Clean(root); }
        }

        static void Names(Action<object, object, string> same)
        {
            foreach (string good in new string[] { "splash.png", "xbs_splash.PNG", "Splash Screen-1.jpg", "a.b.jpeg", "x.bmp" }) same(LoadingArt.PlainPictureName(good), true, "name " + good);
            foreach (string bad in new string[] { null, "", ".png", "..png", "..\\a.png", "../a.png", "sub\\a.png", "sub/a.png", "C:\\a.png", "C:a.png", "\\\\host\\share\\a.png", "a.png:stream.png", "a.exe", "a.png ", "a.png\n",
                "con.png", "NUL.png", "com1.png", "aux .png", "http://host/a.png", "%TEMP%.png", "a.svg", new string('a', 200) + ".png" })
                same(LoadingArt.PlainPictureName(bad), false, "name " + (bad ?? "null"));
        }

        static void Folders(Action<object, object, string> same, string root)
        {
            string game = MadeUpGame(Path.Combine(root, "game"), "splash.png", Config("splash.png"));
            same(LoadingArt.SplashFile(game), Path.Combine(game, "splash.png"), "the named splash picture");
            same(LoadingArt.SplashFile(Path.Combine(root, "none")), null, "no game folder");
            same(LoadingArt.SplashFile(null), null, "no folder set");
            string other = MadeUpGame(Path.Combine(root, "other"), null, Config("missing.png"));
            same(LoadingArt.SplashFile(other), null, "the named file is not there");
            Configure(other, Config("..\\game\\splash.png"));
            same(LoadingArt.SplashFile(other), null, "a path out of the folder");
            Configure(other, "<Game><ShellVisuals SplashScreenImage=");
            same(LoadingArt.SplashFile(other), null, "broken XML");
            File.Copy(Path.Combine(game, "splash.png"), Path.Combine(other, "splash.png"));
            Configure(other, "<!DOCTYPE Game [<!ENTITY a SYSTEM \"file:///c:/windows/win.ini\">]><Game><ShellVisuals SplashScreenImage=\"splash.png\"/></Game>");
            same(LoadingArt.SplashFile(other), null, "XML with a DTD");
            Configure(other, Config("splash.png") + new string(' ', 1100000));
            same(LoadingArt.SplashFile(other), null, "a configuration over 1 MB");
            Directory.CreateDirectory(Path.Combine(other, "folder.png"));
            Configure(other, Config("folder.png"));
            same(LoadingArt.SplashFile(other), null, "a folder of that name");

            string source, own = Path.Combine(root, "own.jpg");
            using (Bitmap b = BrightPicture(800, 600)) b.Save(own, ImageFormat.Jpeg);
            Size window = new Size(640, 360);
            using (Bitmap b = LoadingArt.Choose(own, game, window, out source)) same(source + " " + b.Width, "own 800", "the player's own picture first");
            using (Bitmap b = LoadingArt.Choose("", game, window, out source)) same(source + " " + b.Width, "splash 1920", "then the game folder's");
            using (Bitmap b = LoadingArt.Choose(Path.Combine(root, "gone.png"), game, window, out source)) same(source, "splash", "the own picture is gone");
            using (Bitmap b = LoadingArt.Choose(null, other, window, out source)) same(source + " " + b.Width, "drawn 640", "then the drawn one");
            File.WriteAllText(Path.Combine(game, "splash.png"), "not a picture");
            using (Bitmap b = LoadingArt.Choose("", game, window, out source)) same(source, "drawn", "a splash picture that is none");
        }

        static void Files(Action<object, object, string> same, string root)
        {
            string why, file = Path.Combine(root, "p.png");
            Size s;
            byte[] good;
            using (Bitmap b = BrightPicture(321, 201))
            {
                good = Bytes(b, ImageFormat.Png);
                foreach (ImageFormat f in new ImageFormat[] { ImageFormat.Png, ImageFormat.Jpeg, ImageFormat.Bmp })
                {
                    byte[] coded = Bytes(b, f);
                    same(LoadingArt.Dimensions(coded, out s) + " " + s, "True " + new Size(321, 201), f + " size");
                    File.WriteAllBytes(file, coded);
                    using (Bitmap l = LoadingArt.Load(file, out why)) same(l == null ? why : l.Width + "x" + l.Height, "321x201", f + " read whatever its name");
                }
                same(LoadingArt.Dimensions(Bytes(b, ImageFormat.Gif), out s), false, "GIF is not taken");
            }
            // A size of 60000 x 60000 in the header: refused before the decoder.
            byte[] huge = (byte[])good.Clone();
            huge[18] = 0xEA; huge[19] = 0x60; huge[22] = 0xEA; huge[23] = 0x60;
            File.WriteAllBytes(file, huge);
            same(LoadingArt.Load(file, out why), null, "a huge picture");
            same(why.StartsWith("Its size is 60000 x 60000"), true, "a huge picture's reason: " + why);
            huge[16] = 0xFF;
            same(LoadingArt.Dimensions(huge, out s), false, "a size past 2 billion");
            using (FileStream f = new FileStream(file, FileMode.Create)) f.SetLength(33L * 1024 * 1024);
            same(LoadingArt.Load(file, out why), null, "a file over 32 MB");
            // Cut short and damaged: Windows may show the rows that are there; nothing may throw.
            Random r = new Random(3);
            for (int n = 0; n < 100; n++)
            {
                byte[] bad = (byte[])good.Clone();
                if (n < 40) Array.Resize(ref bad, good.Length * n / 40);
                else for (int i = 0; i < 12; i++) bad[r.Next(bad.Length)] = (byte)r.Next(256);
                File.WriteAllBytes(file, bad);
                using (Bitmap l = LoadingArt.Load(file, out why)) { }
            }
        }

        static void Words(Action<object, object, string> same)
        {
            same(LoadingView.Clock(21.7), "0:21", "clock");
            same(LoadingView.Clock(3671), "1:01:11", "clock, hours");
            same(LoadingView.LeftText(-1), "", "time left unknown");
            same(LoadingView.LeftText(12), "about 15 seconds left", "seconds left");
            same(LoadingView.LeftText(700), "about 12 minutes left", "minutes left");
            LoadingState s = new LoadingState();
            same(s.Percent, -1, "no percentage without a total");
            s.Done = 999; s.Total = 1000;
            same(s.Percent, 99, "99.9 % is not 100");
            s.Done = 1001;
            same(s.Percent, -1, "past the expected total: no percentage");
            foreach (Size area in new Size[] { new Size(1280, 680), new Size(1366, 728), new Size(1920, 1032), new Size(2560, 1392), new Size(3840, 2100), new Size(1080, 1880), new Size(3440, 1400) })
                foreach (float k in new float[] { 1f, 1.25f, 1.5f, 2f })
                {
                    float u;
                    Size w = LoadingForm.Fit(area, k, out u);
                    same(w.Width <= area.Width && w.Height <= area.Height && Math.Abs(w.Width * 9 / 16 - w.Height) <= 1, true, "the window " + w + " fits " + area);
                    using (LoadingView v = new LoadingView(w.Width, w.Height, u, LoadingForm.Steps(true, true), 0, true))
                        same(v.TextArea.Top > v.H * 0.28 && v.SkipRect.X > v.W * 0.35, true, "the text leaves room at " + area + " x" + k);
                }
        }

        // Every colour of text against a white picture under the gradient: at least 4.5 to 1.
        static void Contrast(Action<object, object, string> same)
        {
            using (Bitmap white = new Bitmap(64, 36))
            using (LoadingView v = new LoadingView(1536, 864, 1.02f, LoadingForm.Steps(false, true), 1, false))
            {
                using (Graphics g = Graphics.FromImage(white)) g.Clear(Color.White);
                using (Surface s = v.MakePicture(white, 0))
                {
                    Color worst = s.Bitmap.GetPixel(700, v.TextArea.Top);
                    foreach (Color c in new Color[] { LoadingView.Faint, LoadingView.Soft, LoadingView.Bright, LoadingView.White })
                    {
                        double ratio = (Light(c) + 0.05) / (Light(worst) + 0.05);
                        same(ratio >= 4.5, true, "contrast of " + c + " over a white picture: " + ratio.ToString("0.0"));
                    }
                }
            }
        }

        static double Light(Color c) { return 0.2126 * Linear(c.R) + 0.7152 * Linear(c.G) + 0.0722 * Linear(c.B); }
        static double Linear(int v) { double s = v / 255.0; return s <= 0.03928 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4); }

        // ---- the stages, made up ----

        const string Kept = " Skip or Cancel loses nothing: the next start goes on from here.";

        static LoadingState State(int step, string headline, string count, string note, int done, int total, double left, double elapsed, string line)
        {
            LoadingState s = new LoadingState();
            s.Step = step; s.Headline = headline; s.Count = count; s.Note = note.Trim(); s.Done = done; s.Total = total; s.Left = left;
            s.Began = 1000000 - elapsed * 1000; s.Line = line; s.CanSkip = step == LoadingForm.Pipelines;
            return s;
        }

        static LoadingState Made(string stage)
        {
            const string shaders = "Translating the game's shaders", warm = "Compiling shaders for your graphics card", start = "Starting the game", soon = "Its window appears in about half a minute";
            const string once = "Once per version of Foxhound and set of switches: 2 to 5 minutes. Later starts skip this.";
            switch (stage)
            {
                case "reading": return State(LoadingForm.Shaders, shaders, "Reading the game's files", once, -1, 0, -1, 3, "");
                case "shaders": return State(LoadingForm.Shaders, shaders, "18,000 of 25,765 shaders", once, 18000, 25765, 48, 111, "18000 shaders in the cache, 111 s");
                case "cold":
                    return State(LoadingForm.Pipelines, warm, "2,500 of 88,586 pipelines", "The graphics driver is compiling them anew (after an update, or the first time from this folder). Skip starts the game now; what is made is kept, the next start goes on from here, and the rest is compiled as scenes need them, with a slow picture at first. At most 5 minutes now, the rest on later starts (setting Pipeline warm-up).",
                        2500, 88586, 1962, 57, "2500 of 88586, 57 s, 44 a second");
                case "start": return State(LoadingForm.Starting, start, soon, "F1 while playing: settings, restart, quit. Alt+F4 quits.", -1, 0, -1, 12, "");
                case "first":
                    return State(LoadingForm.Starting, start, soon, "First run on this PC: every scene compiles its pipelines the first time it is shown. The first scene keeps the loading picture while they are made (up to two minutes); later ones can be slow and miss objects for about a minute. The next start compiles them here, ahead, if the game is quit with Alt+F4 or F1's Quit (not ended in the Task Manager). F1 while playing: settings.",
                        -1, 0, -1, 12, "");
                case "runtime": return State(LoadingForm.Runtime, "Fetching Microsoft's Direct3D 12 runtime", "About 20 MB from nuget.org", "Windows 10 needs it, once.", -1, 0, -1, 4, "");
                case "long":
                    return State(LoadingForm.Pipelines, "A headline in a language with very long words that does not fit on one line of even a large window and so is set smaller first and then cut at its end",
                        "1,234,567 of 8,888,888 pipelines of a far larger game than this one ever was or will be in any version", Kept + Kept + Kept + Kept + Kept + Kept + Kept + Kept + Kept + Kept, 1234567, 8888888, 30000, 4000,
                        "without a host pipeline: compute:1, compute:2, pixel:3, vertex:4, compute:5, pixel:6, compute:7, compute:8, compute:9, pixel:10, pixel:11, pixel:12, pixel:13" + new string('.', 90));
            }
            LoadingState s = State(LoadingForm.Pipelines, warm, "41,250 of 88,586 pipelines", "Made once, then quick at every start, until Foxhound or the graphics driver is updated." + Kept, 41250, 88586, 99, 86, "41250 of 88586, 86 s, 482 a second");
            if (stage == "cancel") s.Ending = "Cancelling...";
            return s;
        }

        // ---- pictures of it ----

        static void One(string dir, string name, int width, int height, float scale, Bitmap art, string stage, bool animate)
        {
            float u;
            int bar = (int)(48 * scale);
            Size w = LoadingForm.Fit(new Size(width, height - bar), scale, out u);
            bool runtime = stage == "runtime";
            using (LoadingView v = new LoadingView(w.Width, w.Height, u, LoadingForm.Steps(runtime, true), runtime ? 0 : 1, animate))
            {
                double t = 1000000;
                LoadingState s = Made(stage);
                v.Minimise.Shown = true; v.Cancel.Shown = true; v.Skip.Shown = s.CanSkip;
                v.Cancel.Enabled = v.Skip.Enabled = s.Ending == null;
                v.Skip.Focus = v.Cancel.Hover = stage == "focus";
                v.Update(s, t);
                Surface[] all = new Surface[LoadingView.Copies(animate)];
                for (int i = 0; i < all.Length; i++) all[i] = v.MakePicture(art, i);
                v.SetPictures(all, t);
                // Long enough for the picture to be there and the bar at its end.
                for (int i = 0; i < 12; i++) { t += 800; s.Began += 800; v.Update(s, t); }
                using (Bitmap desk = new Bitmap(width, height, PixelFormat.Format24bppRgb))
                using (Graphics g = Graphics.FromImage(desk))
                {
                    g.Clear(Color.FromArgb(94, 104, 116));
                    using (SolidBrush b = new SolidBrush(Color.FromArgb(40, 44, 52))) g.FillRectangle(b, 0, height - bar, width, bar);
                    g.DrawImage(v.Finished(), new Rectangle((width - w.Width) / 2, (height - bar - w.Height) / 2, w.Width, w.Height), 0, 0, w.Width, w.Height, GraphicsUnit.Pixel);
                    desk.Save(Path.Combine(dir, name + ".png"), ImageFormat.Png);
                }
            }
        }

        // Pictures of whole screens with the window on them. `quick`: a few only.
        public static void Render(string dir, bool quick)
        {
            Directory.CreateDirectory(dir);
            string root = Scratch();
            try
            {
                string game = MadeUpGame(Path.Combine(root, "game"), "splash.png", Config("splash.png")), own = Path.Combine(root, "own.png"), source;
                using (Bitmap b = BrightPicture(2400, 1800)) b.Save(own, ImageFormat.Png);
                Size window = new Size(2048, 1152);
                using (Bitmap mine = LoadingArt.Choose(own, game, window, out source))
                using (Bitmap splash = LoadingArt.Choose("", game, window, out source))
                using (Bitmap drawn = LoadingArt.Choose("", "", window, out source))
                {
                    if (quick)
                    {
                        One(dir, "drawn", 1920, 1080, 1f, drawn, "pipelines", true);
                        One(dir, "drawn-150", 2560, 1440, 1.5f, drawn, "cold", true);
                        One(dir, "own", 1920, 1080, 1f, mine, "shaders", true);
                        return;
                    }
                    foreach (Size screen in new Size[] { new Size(1920, 1080), new Size(2560, 1440) })
                        foreach (float k in new float[] { 1f, 1.5f })
                        {
                            string at = screen.Width + "x" + screen.Height + "-at-" + (int)(k * 100) + "-";
                            int w = screen.Width, h = screen.Height;
                            One(dir, at + "drawn-pipelines", w, h, k, drawn, "pipelines", true);
                            One(dir, at + "drawn-unknown-total", w, h, k, drawn, "reading", true);
                            One(dir, at + "drawn-first-run", w, h, k, drawn, "first", true);
                            One(dir, at + "own-picture-first-compile", w, h, k, mine, "cold", true);
                            One(dir, at + "own-picture-long-text", w, h, k, mine, "long", true);
                            One(dir, at + "game-folder-stand-in-shaders", w, h, k, splash, "shaders", true);
                            One(dir, at + "game-folder-stand-in-starting", w, h, k, splash, "start", true);
                        }
                    One(dir, "extra-focus-on-skip-mouse-on-cancel", 1920, 1080, 1f, drawn, "focus", true);
                    One(dir, "extra-cancelling", 1920, 1080, 1f, drawn, "cancel", true);
                    One(dir, "extra-direct3d-runtime-step", 1920, 1080, 1f, drawn, "runtime", true);
                    One(dir, "extra-animation-off-unknown-total", 1920, 1080, 1f, drawn, "reading", false);
                    One(dir, "extra-1920x1080-at-200", 1920, 1080, 2f, drawn, "cold", true);
                    One(dir, "extra-1920x1080-at-200-first-run", 1920, 1080, 2f, mine, "first", true);
                    One(dir, "extra-1366x768-at-100", 1366, 768, 1f, drawn, "cold", true);
                    One(dir, "extra-3840x2160-at-150", 3840, 2160, 1.5f, drawn, "pipelines", true);
                }
            }
            finally { Clean(root); }
        }

        // ---- the real window ----

        static volatile bool stop, skipped;

        // Plays through the stages. game: a game folder for its splash picture ("": none); own: a picture file;
        // measure: prints the processor time instead; shot: a picture of the window as Windows has it.
        public static void Show(string game, string own, bool measure, string shot)
        {
            using (LoadingForm f = new LoadingForm(Screen.PrimaryScreen.WorkingArea, own, game, false, true))
            {
                f.Skipped += delegate { Console.WriteLine("skip pressed"); skipped = true; };
                f.Cancelled += delegate { Console.WriteLine("cancel pressed"); stop = true; };
                Thread t = new Thread(delegate()
                {
                    try { if (measure) Measure(f, shot); else Play(f); }
                    catch (InvalidOperationException e) { Console.WriteLine("the window is gone: " + e.Message); }
                    try { f.BeginInvoke((Action)f.Close); } catch (InvalidOperationException) { }
                });
                t.IsBackground = true;
                f.Shown += delegate { t.Start(); };
                Application.Run(f);
                Console.WriteLine("closed; the picture was: " + f.PictureSource);
            }
        }

        static void Wait(int ms) { for (int i = 0; i < ms / 50 && !stop; i++) Thread.Sleep(50); }

        static void Say(LoadingForm f, LoadingState s, string count, int done, int total, double left) { f.Report(s.Step, s.Headline, count, s.Note, done, total, left); }

        static void Play(LoadingForm f)
        {
            LoadingState s = Made("shaders"), p = Made("pipelines"), e = Made("start");
            Say(f, s, "Reading the game's files", -1, 0, -1);
            Wait(5000);
            for (int n = 1000; n <= 25000 && !stop; n += 1000)
            {
                f.Line(n + " shaders in the cache, " + n / 1000 + " s");
                Say(f, s, n.ToString("N0") + " of 25,765 shaders", n, 25765, (25765 - n) / 1500.0);
                Wait(600);
            }
            Say(f, p, "Reading the list of pipelines", -1, 0, -1);
            f.CanSkip(true);
            Wait(4000);
            for (int n = 0; n <= 88586 && !stop && !skipped; n += 1250)
            {
                f.Line(n + " of 88586, " + n / 482 + " s, 482 a second");
                Say(f, p, n.ToString("N0") + " of 88,586 pipelines", n, 88586, (88586 - n) / 2500.0);
                Wait(500);
            }
            f.CanSkip(false);
            Say(f, e, e.Count, -1, 0, -1);
            Wait(8000);
        }

        static void Cost(string what, int ms, Action<int> each)
        {
            Process p = Process.GetCurrentProcess();
            TimeSpan before = p.TotalProcessorTime;
            Stopwatch w = Stopwatch.StartNew();
            for (int i = 0; w.ElapsedMilliseconds < ms && !stop; i++) { if (each != null) each(i); Thread.Sleep(500); }
            p.Refresh();
            double used = (p.TotalProcessorTime - before).TotalMilliseconds / w.Elapsed.TotalMilliseconds * 100;
            Console.WriteLine("{0}: {1:0.00} % of one core, {2:0.000} % of this processor; {3:0} MB private", what, used, used / Environment.ProcessorCount, p.PrivateMemorySize64 / 1048576.0);
        }

        static void Measure(LoadingForm f, string shot)
        {
            LoadingState s = Made("shaders"), p = Made("pipelines");
            Console.WriteLine("window " + f.Width + " x " + f.Height);
            Say(f, s, "Reading the game's files", -1, 0, -1);
            Wait(6000);
            Cost("no known end (the light runs)", 15000, null);
            f.CanSkip(true);
            Say(f, p, "0 of 88,586 pipelines", 0, 88586, -1);
            Wait(2000);
            // As `victory warm` at full speed: a line for every 250, two a second.
            Cost("pipelines, two reports a second", 20000, delegate(int i)
            {
                int n = 250 * (i + 1);
                f.Line(n + " of 88586, " + i / 2 + " s, 482 a second");
                Say(f, p, n.ToString("N0") + " of 88,586 pipelines", n, 88586, 170);
            });
            Say(f, p, "40,000 of 88,586 pipelines", 40000, 88586, 170);
            Wait(6000);
            Cost("a still bar (the picture drifts, the clock counts)", 15000, null);
            if (shot != null) f.Invoke((Action)delegate { Shot(f, shot); });
            // A flood of output: how long the window makes a caller wait.
            long most = 0, lines = 0;
            Stopwatch w = Stopwatch.StartNew();
            Thread flood = new Thread(delegate()
            {
                while (w.ElapsedMilliseconds < 5000) { f.Line("line " + lines); Say(f, p, lines.ToString(), (int)(lines % 88586), 88586, 10); lines++; }
            });
            flood.Start();
            while (flood.IsAlive)
            {
                long at = w.ElapsedMilliseconds;
                f.Invoke((Action)delegate { });
                most = Math.Max(most, w.ElapsedMilliseconds - at);
                Thread.Sleep(5);
            }
            Console.WriteLine("{0:N0} lines and reports in 5 s: the window answered within {1} ms at worst", lines, most);
            f.Invoke((Action)delegate { f.WindowState = FormWindowState.Minimized; });
            Wait(2000);
            Cost("minimised", 10000, null);
            f.Invoke((Action)delegate { f.WindowState = FormWindowState.Normal; });
            Wait(1500);
            if (shot != null) f.Invoke((Action)delegate { Shot(f, shot.Replace(".png", "-restored.png")); });
        }

        static void Shot(Form f, string file)
        {
            using (Bitmap b = new Bitmap(f.Width, f.Height, PixelFormat.Format32bppRgb))
            {
                using (Graphics g = Graphics.FromImage(b))
                {
                    IntPtr dc = g.GetHdc();
                    PrintWindow(f.Handle, dc, 2);
                    g.ReleaseHdc(dc);
                }
                b.Save(file, ImageFormat.Png);
            }
        }
    }
}
