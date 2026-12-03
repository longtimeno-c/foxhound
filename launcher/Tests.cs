// Tests of the launcher's decisions, built and run by scripts\test-launcher.ps1 (not part of Foxhound.exe). The PCs are
// made up; nothing here writes a setting or asks for administrator rights.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Windows.Forms;

namespace Foxhound
{
    static class Tests
    {
        static int failed, passed;

        static void Is(object got, object want, string what)
        {
            if (Equals(got, want)) { passed++; return; }
            failed++;
            Console.WriteLine("FAILED " + what + ": got " + (got ?? "null") + ", want " + (want ?? "null"));
        }

        static void Has(string text, string part, string what) { Is((text ?? "").Contains(part) ? part : text, part, what); }

        // A drive: free space, size and what should stay free there, in GB.
        static PageFile.Disk Disk(string letter, double free, double size, bool ssd, double keep)
        {
            PageFile.Disk d = new PageFile.Disk();
            d.Letter = letter; d.Free = free; d.Size = size; d.Ssd = ssd; d.Keep = keep; d.Usable = true;
            return d;
        }

        static PageFile.InUse Used(string letter, double now, double min, double max)
        {
            PageFile.InUse u = new PageFile.InUse();
            u.Drive = letter; u.Now = now; u.Min = min; u.Max = max;
            return u;
        }

        static PageFile.Pc Pc(double ram, string[] files, PageFile.InUse[] used, params PageFile.Disk[] disks)
        {
            PageFile.Pc pc = new PageFile.Pc();
            pc.Ram = ram; pc.Files = files; pc.Used = used == null ? null : new List<PageFile.InUse>(used);
            pc.Disks.AddRange(disks);
            return pc;
        }

        static string[] F(params string[] f) { return f; }
        static PageFile.InUse[] U(params PageFile.InUse[] u) { return u; }

        // The player's PC of the report: 31 GB usable, a page file of at most 20 GB, 359 GB free on C:.
        static PageFile.Pc Player()
        {
            return Pc(31.3, F(@"C:\pagefile.sys 20480 20480"), U(Used("C:", 20, 20, 20)), Disk("C:", 359, 930, true, 37));
        }

        static void Judging()
        {
            PageFile.Verdict v = PageFile.Judge(Player());
            Is(v.State, PageFile.State.Short, "31.3 + 20 GB");
            Has(v.Text, "at most 51 GB", "its sum"); Has(v.Text, "That is 1 GB under the 52 GB", "how far under");
            Has(v.Why, "can start and may run fine", "1 GB under is no alarm");
            // 32 GB as Windows reports it with the README's least page file: 51.93 GB.
            Is(PageFile.Judge(Pc(31.93, F(@"C:\pagefile.sys 20480 20480"), U(Used("C:", 20, 20, 20)), Disk("C:", 100, 930, true, 37))).State, PageFile.State.Ok, "a 32 GB PC with 20 GB");
            Is(PageFile.Judge(Pc(31.49, F(@"C:\pagefile.sys 20480 20480"), null, Disk("C:", 100, 930, true, 37))).State, PageFile.State.Short, "51.49 GB");
            v = PageFile.Judge(Pc(31.9, F(), U(), Disk("C:", 100, 930, true, 37)));
            Is(v.State, PageFile.State.Short, "no page file"); Has(v.Text, "no page file", "said so"); Has(v.Why, "probably close", "far under");
            Is(PageFile.Judge(Pc(63.8, F(), U(), Disk("C:", 100, 930, true, 37))).State, PageFile.State.Ok, "64 GB, no page file");
            // Managed by Windows: as far as the drive's room and Windows' cap go.
            Is(PageFile.Judge(Pc(31.9, F(@"?:\pagefile.sys"), U(Used("C:", 8, 2, 95)), Disk("C:", 300, 930, true, 37))).State, PageFile.State.Ok, "automatic with room");
            Is(PageFile.Judge(Pc(31.9, F(@"?:\pagefile.sys"), U(Used("C:", 3, 2, 95)), Disk("C:", 6, 930, true, 37))).State, PageFile.State.Short, "automatic on a full drive");
            Is(PageFile.Judge(Pc(31.9, F(@"C:\pagefile.sys 0 0"), U(Used("C:", 8, 2, 14)), Disk("C:", 100, 119, true, 37))).State, PageFile.State.Short, "Windows' cap on a 119 GB drive");
            // A large maximum the drive has no room for.
            v = PageFile.Judge(Pc(31.9, F(@"C:\pagefile.sys 1024 32768"), U(Used("C:", 1, 1, 32)), Disk("C:", 6, 930, true, 37)));
            Is(v.State, PageFile.State.Short, "no room to grow"); Has(v.Text, "room for only 7 GB", "said so");
            Is(PageFile.Judge(Pc(31.9, F(@"C:\pagefile.sys 10240 10240", @"D:\pagefile.sys 16384 16384"), U(Used("C:", 10, 10, 10), Used("D:", 16, 16, 16)), Disk("C:", 5, 220, true, 20), Disk("D:", 50, 930, false, 5))).State, PageFile.State.Ok, "two files add up");
            // Set, but Windows has not started since.
            PageFile.Pc after = Player();
            after.Files = F(@"C:\pagefile.sys 32768 32768");
            v = PageFile.Judge(after);
            Is(v.State, PageFile.State.Waiting, "changed, not restarted"); Has(v.Text, "at most 51 GB", "until then"); Has(v.Text, "about 63 GB", "after it");
            after.Used = new List<PageFile.InUse>(U(Used("C:", 32, 32, 32)));
            Is(PageFile.Judge(after).State, PageFile.State.Ok, "restarted");
            after = Player();
            after.Files = F(@"?:\pagefile.sys");
            Is(PageFile.Judge(after).State, PageFile.State.Waiting, "made automatic, not restarted");
            after = Pc(31.9, F(@"D:\pagefile.sys 32768 32768"), U(), Disk("C:", 10, 220, true, 37), Disk("D:", 300, 930, false, 5));
            Is(PageFile.Judge(after).State, PageFile.State.Waiting, "first page file, not restarted");
            // A larger one not in use yet, where the present one is enough: nothing to wait for.
            Is(PageFile.Judge(Pc(31.9, F(@"C:\pagefile.sys 32768 32768"), U(Used("C:", 24, 24, 24)), Disk("C:", 100, 930, true, 37))).State, PageFile.State.Ok, "enough either way");
            Is(PageFile.Judge(Pc(0, F(), null)).State, PageFile.State.Unknown, "RAM not known");
            Is(PageFile.Judge(Pc(31.9, null, null)).State, PageFile.State.Unknown, "settings not readable");
        }

        static string After(PageFile.Plan p) { return p.Problem != null ? "problem" : string.Join("|", p.After); }

        static void Planning()
        {
            PageFile.Plan p = PageFile.MakePlan(Player());
            Is(After(p), @"C:\pagefile.sys 32768 32768", "the player's fix"); Is(p.FreeAfter, 347.0, "its free space"); Is(p.Now, "C: 20 GB, fixed size", "as it was");
            p = PageFile.MakePlan(Pc(31.9, F(@"?:\pagefile.sys"), U(Used("C:", 3, 2, 95)), Disk("C:", 6, 220, true, 37), Disk("D:", 300, 930, false, 5)));
            Is(After(p), @"D:\pagefile.sys 32768 32768", "automatic on a full C:"); Has(p.Note, "The page file on C: goes away", "said so");
            p = PageFile.MakePlan(Pc(31.9, F(), U(), Disk("C:", 300, 930, true, 37), Disk("D:", 900, 930, false, 5)));
            Is(After(p), @"C:\pagefile.sys 32768 32768", "none: the SSD before the roomier hard disk");
            // The other file stays, and counts.
            p = PageFile.MakePlan(Pc(31.9, F(@"C:\pagefile.sys 8192 8192", @"E:\pagefile.sys 0 0"), U(Used("C:", 8, 8, 8), Used("E:", 2, 1, 27)), Disk("C:", 20, 220, true, 37), Disk("D:", 300, 930, false, 5), Disk("E:", 3, 220, true, 5)));
            Is(After(p), @"C:\pagefile.sys 8192 8192|E:\pagefile.sys 0 0|D:\pagefile.sys 24576 24576", "several files");
            p = PageFile.MakePlan(Pc(31.9, F(@"c:\pagefile.sys 4096 8192", @"D:\pagefile.sys 4096 8192"), U(Used("C:", 4, 4, 8), Used("D:", 4, 4, 8)), Disk("C:", 30, 220, true, 37), Disk("D:", 300, 930, false, 5)));
            Is(After(p), @"c:\pagefile.sys 4096 8192|D:\pagefile.sys 24576 24576", "the file there grows, the other stays");
            // A fuller drive: smaller, never under 24 GB on a 32 GB PC.
            p = PageFile.MakePlan(Pc(31.9, F(), U(), Disk("C:", 65, 220, true, 37)));
            Is(After(p), @"C:\pagefile.sys 28672 28672", "28 GB have room");
            p = PageFile.MakePlan(Pc(31.9, F(), U(), Disk("C:", 60.9, 220, true, 37)));
            Is(After(p), "problem", "23 GB are too few"); Has(p.Problem, "C: has 61 GB free, and 37 GB should stay free there", "explained"); Has(p.Problem, "24 GB needed", "how much");
            Is(After(PageFile.MakePlan(Pc(15.9, F(@"?:\pagefile.sys"), U(Used("C:", 8, 2, 48)), Disk("C:", 300, 930, true, 37)))), @"C:\pagefile.sys 49152 49152", "16 GB of RAM");
            PageFile.Disk usb = Disk("F:", 3000, 3700, true, 5);
            usb.Usable = false;
            Is(After(PageFile.MakePlan(Pc(31.9, F(), U(), Disk("C:", 10, 220, true, 37), usb))), "problem", "never an external drive");
            Is(After(PageFile.MakePlan(Pc(31.9, F(@"C:\other\paging.sys 100 100"), U(), Disk("C:", 300, 930, true, 37)))), "problem", "an unusual setting is left alone");
            Is(After(PageFile.MakePlan(Pc(31.9, null, null, Disk("C:", 300, 930, true, 37)))), "problem", "settings not readable");
            // Whatever the fix sets clears the line, before (waiting) and after the restart.
            foreach (double ram in new double[] { 7.8, 15.4, 23.6, 27.7, 31.1, 31.9, 47.8 })
                foreach (double free in new double[] { 70, 90, 400 })
                {
                    PageFile.Pc pc = Pc(ram, F(@"C:\pagefile.sys 2048 2048"), U(Used("C:", 2, 2, 2)), Disk("C:", free, 930, true, 37));
                    p = PageFile.MakePlan(pc);
                    if (p.Problem != null) continue;
                    pc.Files = p.After;
                    Is(PageFile.Judge(pc).State, PageFile.State.Waiting, "fixed, waiting: " + ram + " GB, " + free + " free");
                    pc.Disks[0].Free = p.FreeAfter;
                    pc.Used = new List<PageFile.InUse>(U(Used("C:", p.Size, p.Size, p.Size)));
                    Is(PageFile.Judge(pc).State, PageFile.State.Ok, "fixed, restarted: " + ram + " GB, " + free + " free");
                    Is(p.FreeAfter >= 37, true, "space kept: " + ram + " GB, " + free + " free");
                }
        }

        static void Applying()
        {
            PageFile.Plan p = PageFile.MakePlan(Player());
            string[] now = p.Before;
            string saved = null, ran = null, error;
            Func<string[]> read = delegate { return now; };
            Action<string> save = delegate(string t) { saved = t; };
            DateTime when = new DateTime(2026, 1, 2, 3, 4, 5);
            string command = "add \"HKLM\\" + PageFile.Key + "\" /v PagingFiles /t REG_MULTI_SZ /d \"C:\\pagefile.sys 32768 32768\" /f";
            Is(PageFile.Apply(p, when, read, save, delegate(string a) { ran = a; Is(saved != null, true, "saved before the change"); now = p.After; return 0; }, out error), PageFile.Result.Done, "done");
            Is(ran, command, "the one command");
            Has(saved, "before: C:\\pagefile.sys 20480 20480", "the old values saved"); Has(saved, "/d \"C:\\pagefile.sys 20480 20480\" /f", "the way back saved");
            now = p.Before;
            Is(PageFile.Apply(p, when, read, save, delegate(string a) { throw new Win32Exception(1223); }, out error), PageFile.Result.Declined, "declined");
            Is(PageFile.Apply(p, when, read, save, delegate(string a) { throw new Win32Exception(2); }, out error), PageFile.Result.Failed, "reg.exe did not start"); Has(error, "was not made", "said so");
            Is(PageFile.Apply(p, when, read, save, delegate(string a) { return 1; }, out error), PageFile.Result.Failed, "reg.exe failed"); Has(error, "code 1", "said so");
            // reg.exe says all is well, and nothing changed.
            Is(PageFile.Apply(p, when, read, save, delegate(string a) { return 0; }, out error), PageFile.Result.Failed, "not believed"); Has(error, "was not made", "said so");
            Is(PageFile.Apply(p, when, read, save, delegate(string a) { now = F("?:\\pagefile.sys"); return 0; }, out error), PageFile.Result.Failed, "another value"); Has(error, "?:\\pagefile.sys", "said which");
            now = p.Before;
            Is(PageFile.Apply(p, when, read, save, delegate(string a) { now = null; return 0; }, out error), PageFile.Result.Failed, "not readable afterwards"); Has(error, "not known", "said so");
            // Changed by someone else meanwhile, or not saved: nothing runs.
            Func<string, int> never = delegate(string a) { Is("ran", "not run", "nothing may run"); return 0; };
            now = F(@"D:\pagefile.sys 1024 1024");
            Is(PageFile.Apply(p, when, read, save, never, out error), PageFile.Result.Failed, "changed meanwhile");
            now = p.Before;
            Is(PageFile.Apply(p, when, read, delegate(string t) { throw new IOException("full"); }, never, out error), PageFile.Result.Failed, "not saved");
            foreach (string bad in new string[] { "C:\\pagefile.sys 1 1\" /f & calc", "C:\\pagefile.sys 1 1\n", "\\\\server\\pagefile.sys", "C:\\pagefile.sys\\0x", "" })
            {
                bool refused = false;
                try { PageFile.RegArguments("HKLM\\x", F(bad)); } catch (ArgumentException) { refused = true; }
                Is(refused, true, "refused: " + bad);
            }
        }

        // ---- the windows, drawn ----

        static List<Prereqs.Row> Rows(PageFile.Pc pc, bool stops, bool ram)
        {
            List<Prereqs.Row> rows = new List<Prereqs.Row>();
            rows.Add(new Prereqs.Row("AVX2", true, "present"));
            if (stops)
            {
                Prereqs.Row cpp = new Prereqs.Row("C++ runtime", "Microsoft's Visual C++ runtime (x64) was not found.", "victory.exe and the game need it and would stop at the start (\"VCRUNTIME140.dll was not found\").", "Install it from Microsoft: https://aka.ms/vs/17/release/vc_redist.x64.exe");
                cpp.Stops = true;
                rows.Add(cpp);
            }
            else rows.Add(new Prereqs.Row("C++ runtime", true, "Microsoft Visual C++ 2015-2022 (x64) is installed"));
            rows.Add(new Prereqs.Row("Free space", true, "C: 359 GB free (the game, Foxhound's caches, NVIDIA's shader cache)"));
            rows.Add(new Prereqs.Row("GPU scheduling", true, "hardware-accelerated GPU scheduling is on"));
            rows.Add(new Prereqs.Row("Graphics driver", true, "NVIDIA GeForce RTX 5070: 591.44 (32.0.15.9144), from 2025-12-01"));
            rows.Add(Prereqs.PageFileRow(PageFile.Judge(pc)));
            rows.Add(ram
                ? new Prereqs.Row("Free RAM", "18.4 GB of RAM is free now. While playing, the game holds 14-21 GB of it.",
                    "The game can start. If less than about 1 GB stays free while you play, buildings vanish, textures blur, and about a fifth of the frames are lost.",
                    "Close what you can of: Chrome (2.1 GB), Discord (0.6 GB).")
                : new Prereqs.Row("Free RAM", true, "24.1 GB free"));
            return rows;
        }

        static void Draw(Form f, string file)
        {
            using (f)
            {
                f.StartPosition = FormStartPosition.Manual;
                f.Location = new Point(-20000, -20000);
                f.Show();
                Application.DoEvents();
                using (Bitmap b = new Bitmap(f.Width, f.Height))
                {
                    f.DrawToBitmap(b, new Rectangle(0, 0, b.Width, b.Height));
                    b.Save(file, ImageFormat.Png);
                }
            }
        }

        static void Render(string dir)
        {
            PageFile.Pc waiting = Player(), full = Pc(31.9, F(@"?:\pagefile.sys"), U(Used("C:", 3, 2, 95)), Disk("C:", 6, 220, true, 37));
            waiting.Files = F(@"C:\pagefile.sys 32768 32768");
            PageFile.Pc fine = Player();
            fine.Files = waiting.Files;
            fine.Used = new List<PageFile.InUse>(U(Used("C:", 32, 32, 32)));
            Draw(new CheckForm(Rows(Player(), false, true), false), Path.Combine(dir, "check.png"));
            Draw(new CheckForm(Rows(Player(), true, true), true), Path.Combine(dir, "play.png"));
            Draw(new CheckForm(Rows(waiting, false, false), false), Path.Combine(dir, "waiting.png"));
            Draw(new CheckForm(Rows(fine, false, false), false), Path.Combine(dir, "fine.png"));
            Draw(new PageFileForm(PageFile.MakePlan(Player())), Path.Combine(dir, "fix.png"));
            Draw(new PageFileForm(PageFile.MakePlan(full)), Path.Combine(dir, "fix-no-room.png"));
            PageFileForm done = new PageFileForm(PageFile.MakePlan(Player()));
            done.Finished(PageFile.Result.Done, null, "page-file-before-20260102-030405.txt");
            Draw(done, Path.Combine(dir, "fix-done.png"));
            PageFileForm no = new PageFileForm(PageFile.MakePlan(Player()));
            no.Finished(PageFile.Result.Declined, null, "");
            Draw(no, Path.Combine(dir, "fix-declined.png"));
        }

        // The checklist before Play, pressed through: Fix page file..., Cancel there, Play anyway. Its windows show for a moment.
        static void PressThrough()
        {
            string[] press = { "Fix page file...", "Cancel", "Play anyway" };
            int at = 0, checks = 0;
            using (Timer t = new Timer())
            {
                t.Interval = 200;
                t.Tick += delegate
                {
                    Form f = Form.ActiveForm ?? (Application.OpenForms.Count > 0 ? Application.OpenForms[Application.OpenForms.Count - 1] : null);
                    if (f == null || at >= press.Length) return;
                    Button b = Find(f, press[at]);
                    if (b != null) { at++; b.PerformClick(); }
                };
                t.Start();
                bool play = CheckForm.Ask(null, delegate { checks++; return Rows(Player(), false, false); }, delegate { return PageFile.MakePlan(Player()); }, true);
                Is(play, true, "play anyway"); Is(at, 3, "every button found"); Is(checks, 2, "checked again after the fix's window");
            }
            Is(CheckForm.Ask(null, delegate { return new List<Prereqs.Row>(); }, null, true), true, "nothing amiss: no window before Play");
        }

        static Button Find(Control on, string text)
        {
            foreach (Control c in on.Controls)
            {
                Button b = c as Button ?? Find(c, text);
                if (b != null && b.Text == text) return b;
            }
            return null;
        }

        static void ThisPc()
        {
            PageFile.Pc pc = PageFileWindows.Read(delegate { return 0; });
            Console.WriteLine("RAM {0:0.00} GB, settings: {1}", pc.Ram, pc.Files == null ? "not readable" : string.Join("; ", pc.Files));
            if (pc.Used != null) foreach (PageFile.InUse u in pc.Used) Console.WriteLine("in use: {0} {1:0.00} GB now, {2:0.00} to {3:0.00}", u.Drive, u.Now, u.Min, u.Max);
            foreach (PageFile.Disk d in pc.Disks) Console.WriteLine("{0} {1:0}/{2:0} GB free, ssd {3}, usable {4}, keep {5:0}", d.Letter, d.Free, d.Size, d.Ssd, d.Usable, d.Keep);
            PageFile.Verdict v = PageFile.Judge(pc);
            Console.WriteLine(v.State + ": " + v.Text);
            PageFile.Plan p = PageFile.MakePlan(pc);
            Console.WriteLine("the fix would propose: " + (p.Problem ?? p.Then));
        }

        [STAThread]
        static int Main(string[] args)
        {
            Native.SetProcessDPIAware();
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Judging();
            Planning();
            Applying();
            LoadingPreview.Checks(Is);
            string game = "", own = "", shot = null;
            for (int i = 0; i < args.Length; i++)
            {
                if (args[i] == "--render" && i + 1 < args.Length) { Render(args[i + 1]); PressThrough(); }
                if (args[i] == "--this-pc") ThisPc();
                // The loading screen (LoadingPreview.cs).
                if (args[i] == "--game" && i + 1 < args.Length) game = args[i + 1];
                if (args[i] == "--own" && i + 1 < args.Length) own = args[i + 1];
                if (args[i] == "--shot" && i + 1 < args.Length) shot = args[i + 1];
                if (args[i] == "--loading" && i + 1 < args.Length) LoadingPreview.Render(args[i + 1], false);
                if (args[i] == "--loading-quick" && i + 1 < args.Length) LoadingPreview.Render(args[i + 1], true);
                if (args[i] == "--loading-show") LoadingPreview.Show(game, own, false, shot);
                if (args[i] == "--loading-cost") LoadingPreview.Show(game, own, true, shot);
            }
            Console.WriteLine(passed + " checks passed, " + failed + " failed");
            return failed == 0 ? 0 : 1;
        }
    }
}
