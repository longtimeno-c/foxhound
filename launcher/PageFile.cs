// The page file: whether RAM and page file are enough for the game, and the launcher's fix when they are not.
//
// The commit limit (RAM + page files) is what Windows can give programs in all. While the game runs the test PC
// commits about 48 GB of it, 49 GB at most; past the limit allocations fail and the title stops ("Failed to
// allocate ..."). Foxhound asks for 52 GB: what was measured and some 3 GB to spare.
//
// Whole gigabytes are compared. A 32 GB PC reports 31.9 GB, so 32 GB with a 20 GB page file, the least the README
// asks for, comes to 51.9 and used to be warned about. From 51.5 GB it now passes; nothing else of the rule is looser.
//
// The decisions (Judge, MakePlan, Apply) are given the PC as data and touch nothing: launcher\Tests.cs runs them on
// made-up PCs. PageFileWindows reads the real one. The one change is the value PagingFiles that Windows' own
// "Virtual memory" window writes. It is made by Windows' signed reg.exe behind Windows' administrator prompt, so
// nothing of Foxhound runs as administrator. The PC is never restarted from here.
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;

namespace Foxhound
{
    static class PageFile
    {
        // RAM and page files at least, in GB, and the most the test PC was seen to use.
        public const double Needed = 52, MostSeen = 49;
        // What the fix aims at, and the least it settles for on a fuller drive (32 GB of RAM: 32 and 24 GB of page file).
        const double Aim = 64, AimLeast = 56;

        // One setting of the registry's PagingFiles: "D:\pagefile.sys 20480 32768" (MB); without sizes or with "0 0"
        // Windows manages the size; "?:\pagefile.sys" is "automatically manage for all drives".
        public class Entry
        {
            public string Raw, Drive;       // Drive: "D:", or "?:"
            public double Min, Max;         // GB
            public bool Managed, Plain;     // Plain: just as Windows writes them, so it can be kept or replaced safely
            public bool Auto { get { return Drive == "?:"; } }
        }

        // A page file in use since Windows started, in GB.
        public class InUse { public string Drive; public double Now, Min, Max; }

        public class Disk
        {
            public string Letter;           // "C:"
            public double Free, Size;       // GB
            public bool Usable;             // a fixed internal drive with NTFS
            public bool Ssd;
            public double Keep;             // GB to leave free there (Windows, the caches)
        }

        public class Pc
        {
            public double Ram;              // GB usable; 0: not known
            public string[] Files;          // PagingFiles; null: not readable
            public List<InUse> Used;        // null: not known
            public List<Disk> Disks = new List<Disk>();
            public string SystemDrive = "C:";
            public Disk DiskOf(string letter) { return Disks.Find(delegate(Disk d) { return d.Letter == letter; }); }
            public InUse UsedOn(string letter) { return Used == null ? null : Used.Find(delegate(InUse u) { return u.Drive == letter; }); }
            public double NowOn(string letter) { InUse u = UsedOn(letter); return u == null ? 0 : u.Now; }
        }

        // Waiting: set well enough, but Windows reads the setting only when it starts.
        public enum State { Ok, Short, Waiting, Unknown }

        public class Verdict
        {
            public State State;
            public string Text = "", Why = "", Fix = "";
        }

        static readonly Regex plain = new Regex(@"^([A-Z]|\?):\\pagefile\.sys( +[0-9]{1,7} +[0-9]{1,7})?\z", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

        public static List<Entry> Parse(string[] files)
        {
            List<Entry> list = new List<Entry>();
            foreach (string raw in Clean(files))
            {
                Entry e = new Entry();
                e.Raw = raw;
                e.Plain = plain.IsMatch(raw);
                e.Drive = raw.Length > 1 && raw[1] == ':' ? raw.Substring(0, 2).ToUpperInvariant() : "";
                string[] p = raw.Split(new char[] { ' ' }, StringSplitOptions.RemoveEmptyEntries);
                long min = 0, max = 0;
                bool sized = p.Length >= 3 && long.TryParse(p[p.Length - 2], out min) && long.TryParse(p[p.Length - 1], out max);
                e.Managed = e.Auto || !sized || (min == 0 && max == 0);
                if (!e.Managed) { e.Min = min / 1024.0; e.Max = Math.Max(min, max) / 1024.0; }
                list.Add(e);
            }
            return list;
        }

        static double Whole(double gb) { return Math.Round(gb, MidpointRounding.AwayFromZero); }

        static bool Enough(double gb) { return Whole(gb) >= Needed; }

        // How large the page file of `e` can get, in GB: its maximum, or Windows' own cap (three times the RAM or 4 GB, at
        // most an eighth of the drive), and never more than the drive has room for. -1: not known. Issue #9: a PC with
        // 32 GB of RAM and a managed file on a full drive stopped at a limit of 35 GB as the world loaded.
        static double CanReach(Pc pc, Entry e)
        {
            string drive = e.Auto ? pc.SystemDrive : e.Drive;
            Disk d = pc.DiskOf(drive);
            if (e.Managed) return d == null ? -1 : Math.Min(pc.NowOn(drive) + d.Free, Math.Min(Math.Max(3 * pc.Ram, 4), d.Size / 8));
            if (pc.Used == null) return e.Max;
            if (d == null) return pc.UsedOn(drive) != null ? e.Max : 0;     // the drive is gone
            return Math.Min(e.Max, pc.NowOn(drive) + d.Free);
        }

        // Whether the settings are not the ones in use since Windows started.
        static bool NotInUseYet(Pc pc, List<Entry> entries)
        {
            if (pc.Used == null) return false;
            foreach (Entry e in entries)
            {
                // (A file whose size Windows manages has a least and a most size that differ.)
                if (e.Auto)
                {
                    if (!pc.Used.Exists(delegate(InUse u) { return u.Max > u.Min; })) return true;
                    continue;
                }
                InUse used = pc.UsedOn(e.Drive);
                if (used == null || (e.Managed ? used.Max <= used.Min : Math.Abs(used.Max - e.Max) > 0.1)) return true;
            }
            return false;
        }

        public static Verdict Judge(Pc pc)
        {
            Verdict v = new Verdict();
            v.State = State.Unknown; v.Text = "not known";
            if (pc.Ram <= 0 || pc.Files == null) return v;
            List<Entry> entries = Parse(pc.Files);
            double files = 0;
            bool managed = false, unknown = false, noRoom = false;
            foreach (Entry e in entries)
            {
                double can = CanReach(pc, e);
                if (can < 0) { unknown = true; continue; }
                files += can;
                managed |= e.Managed;
                noRoom |= !e.Managed && can < e.Max - 0.5;
            }
            double all = pc.Ram + files;
            if (!Enough(all) && unknown) return v;
            string sum = string.Format("{0:0} GB of RAM and ", pc.Ram) + string.Format(
                entries.Count == 0 ? "no page file"
                : managed ? "a page file that Windows manages and can grow to about {0:0} GB"
                : noRoom ? "a page file whose drive has room for only {0:0} GB of it"
                : "a page file of at most {0:0} GB", files);
            if (Enough(all))
            {
                double now = pc.Ram;
                if (pc.Used != null)
                    foreach (InUse u in pc.Used)
                    {
                        Disk d = pc.DiskOf(u.Drive);
                        now += d == null ? u.Max : Math.Min(u.Max, u.Now + d.Free);
                    }
                if (NotInUseYet(pc, entries) && !Enough(now))
                {
                    v.State = State.Waiting;
                    v.Text = string.Format("The new setting is saved and waits for a restart of Windows. Until then Windows can give programs at most {0:0} GB of memory; after it, about {1:0} GB.", now, all);
                    v.Why = "The game can start now, but until the restart it may still close with \"Failed to allocate\".";
                    v.Fix = "Restart Windows. Choose Restart: Shut down may not apply it. If you have restarted since, Windows could not make the file: check the free space on its drive.";
                    return v;
                }
                v.State = State.Ok;
                v.Text = string.Format("{0}: {1:0} GB (needed: {2:0})", sum, all, Needed);
                return v;
            }
            v.State = State.Short;
            v.Text = string.Format("Windows can give programs at most {0:0} GB of memory on this PC: {1}. That is {2:0} GB under the {3:0} GB Foxhound asks for. This is a Windows setting, not a mistake in Foxhound's setup.",
                all, sum, Needed - Whole(all), Needed);
            v.Why = Whole(all) >= MostSeen
                ? string.Format("The game can start and may run fine: the test PC used up to {0:0} GB while playing. If Windows runs out, the game closes with \"Failed to allocate\".", MostSeen)
                : string.Format("The game can start, but it will probably close with \"Failed to allocate\": the test PC used up to {0:0} GB while playing.", MostSeen);
            v.Fix = "A larger page file (disk space Windows uses as extra memory). \"Fix page file...\" shows the change first and makes it only if you agree. Then restart Windows.";
            return v;
        }

        // What the fix would do. Problem != null: nothing can be done, and why.
        public class Plan
        {
            public string Problem;
            public string[] Before, After;
            public string Drive;
            public double Size, FreeAfter, Total;   // GB
            public string Now = "", Then = "", Note = "";
        }

        static string Describe(Pc pc, List<Entry> entries)
        {
            if (entries.Count == 0) return "no page file";
            List<string> parts = new List<string>();
            foreach (Entry e in entries)
            {
                double now = pc.NowOn(e.Auto ? pc.SystemDrive : e.Drive);
                string size = now > 0 ? string.Format(" ({0:0.#} GB now{1})", now, e.Auto ? " on " + pc.SystemDrive : "") : "";
                if (e.Auto) parts.Add("managed by Windows on all drives" + size);
                else if (e.Managed) parts.Add(e.Drive + " managed by Windows" + size);
                else if (Math.Abs(e.Min - e.Max) < 0.01) parts.Add(string.Format("{0} {1:0.#} GB, fixed size", e.Drive, e.Max));
                else parts.Add(string.Format("{0} {1:0.#} to {2:0.#} GB", e.Drive, e.Min, e.Max));
            }
            return string.Join("; ", parts.ToArray());
        }

        public const string ByHand = "To set it by hand: Start, type \"View advanced system settings\", then Performance: Settings, Advanced, Virtual memory: Change.";

        // A page file of a fixed size that brings RAM and page files to about 64 GB (at least 56 on a fuller drive), on
        // the drive that has one, else on an SSD, else on the drive with the most room. Other page files stay, except
        // "automatically manage", which Windows does not combine with sizes of one's own.
        public static Plan MakePlan(Pc pc)
        {
            Plan p = new Plan();
            p.Before = pc.Files;
            if (pc.Ram <= 0 || pc.Files == null) { p.Problem = "Windows' page file settings could not be read. " + ByHand; return p; }
            List<Entry> entries = Parse(pc.Files);
            if (entries.Exists(delegate(Entry e) { return !e.Plain; }))
            {
                p.Problem = "This PC's page file has an unusual setting (" + string.Join("; ", Clean(pc.Files)) + "), which the launcher leaves alone. " + ByHand;
                return p;
            }
            double ram = Math.Ceiling(pc.Ram / 4) * 4;      // as sold: 31.3 GB usable is a 32 GB PC
            Disk best = null;
            double bestSize = 0, least = double.MaxValue;
            int bestRank = -1;
            foreach (Disk d in pc.Disks)
            {
                if (!d.Usable) continue;
                double others = 0;
                foreach (Entry e in entries) if (!e.Managed && e.Drive != d.Letter) others += CanReach(pc, e);
                double want = Math.Max(8, Math.Ceiling(Aim - ram - others)), enough = Math.Max(4, Math.Ceiling(AimLeast - ram - others));
                least = Math.Min(least, enough);
                // (The space of the page file there now is used again.)
                double size = Math.Min(want, Math.Floor(d.Free + pc.NowOn(d.Letter) - d.Keep));
                if (size < enough) continue;
                bool has = entries.Exists(delegate(Entry e) { return e.Drive == d.Letter || (e.Auto && d.Letter == pc.SystemDrive); });
                int rank = (size == want ? 4 : 0) + (has ? 2 : 0) + (d.Ssd ? 1 : 0);
                if (rank < bestRank || (rank == bestRank && d.Free <= best.Free)) continue;
                best = d; bestSize = size; bestRank = rank;
            }
            if (best == null)
            {
                List<string> had = new List<string>();
                foreach (Disk d in pc.Disks)
                    if (d.Usable) had.Add(string.Format("{0} has {1:0} GB free{2}, and {3:0} GB should stay free there", d.Letter, d.Free,
                        pc.NowOn(d.Letter) > 0 ? string.Format(" beside its page file of {0:0} GB", pc.NowOn(d.Letter)) : "", d.Keep));
                p.Problem = had.Count == 0
                    ? "No internal drive was found that can hold a page file. " + ByHand
                    : string.Format("No internal drive has room for a page file of the {0:0} GB needed, with some space left for Windows and the caches: {1}. Free some space, then check this PC again.", least, string.Join("; ", had.ToArray()));
                return p;
            }
            p.Drive = best.Letter;
            p.Size = bestSize;
            p.FreeAfter = best.Free + pc.NowOn(best.Letter) - bestSize;
            p.Total = pc.Ram + bestSize;
            List<string> after = new List<string>();
            bool auto = false;
            foreach (Entry e in entries)
            {
                if (e.Auto) { auto = true; continue; }
                if (e.Drive == best.Letter) continue;
                after.Add(e.Raw);
                if (!e.Managed) p.Total += CanReach(pc, e);
            }
            if (auto) p.Note = "Windows no longer manages the size by itself." + (best.Letter != pc.SystemDrive ? " The page file on " + pc.SystemDrive + " goes away." : "");
            else if (after.Count > 0) p.Note = "The page file settings of other drives stay as they are.";
            string mb = ((long)bestSize * 1024).ToString(CultureInfo.InvariantCulture);
            after.Add(best.Letter + "\\pagefile.sys " + mb + " " + mb);
            p.After = after.ToArray();
            p.Now = Describe(pc, entries);
            p.Then = Describe(pc, Parse(p.After));
            return p;
        }

        public const string Key = @"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";

        // reg.exe's arguments that write `files` to the value PagingFiles of `key`. Only entries of the plain form pass.
        public static string RegArguments(string key, string[] files)
        {
            foreach (string f in files) if (!plain.IsMatch(f)) throw new ArgumentException("not a plain page file entry: " + f);
            return "add \"" + key + "\" /v PagingFiles /t REG_MULTI_SZ /d \"" + string.Join(@"\0", files) + "\" /f";
        }

        static string[] Clean(string[] files)
        {
            List<string> l = new List<string>();
            foreach (string f in files ?? new string[0]) if (f.Trim().Length > 0) l.Add(f.Trim());
            return l.ToArray();
        }

        static bool Same(string[] a, string[] b)
        {
            return a != null && b != null && string.Join("\n", Clean(a)).Equals(string.Join("\n", Clean(b)), StringComparison.OrdinalIgnoreCase);
        }

        // The text kept of the settings before the change, with the way back.
        public static string Backup(Plan p, DateTime when)
        {
            string[] before = Clean(p.Before);
            StringBuilder b = new StringBuilder();
            b.Append("Foxhound launcher: the page file settings before its change of ").Append(when.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture)).Append("\r\n\r\n");
            b.Append("Before: ").Append(p.Now).Append("\r\nAfter:  ").Append(p.Then).Append("\r\n\r\n");
            b.Append("Windows' own values (PagingFiles; least and most size in MB; no sizes, 0 0 or \"?:\": managed by Windows)\r\n");
            foreach (string f in before) b.Append("  before: ").Append(f).Append("\r\n");
            if (before.Length == 0) b.Append("  before: none (no page file)\r\n");
            foreach (string f in p.After) b.Append("  after:  ").Append(f).Append("\r\n");
            b.Append("\r\nTo go back, either\r\n");
            b.Append("- set what \"Before\" says: Start, type \"View advanced system settings\", then Performance: Settings, Advanced, Virtual memory: Change; or\r\n");
            b.Append("- open Command Prompt as administrator and run this one line:\r\n\r\nreg ").Append(RegArguments("HKLM\\" + Key, before)).Append("\r\n\r\n");
            b.Append("Then restart Windows.\r\n");
            return b.ToString();
        }

        public enum Result { Done, Declined, Failed }

        // Makes the change of `p`: `read` gives PagingFiles as it is, `save` keeps the backup's text, `run` runs reg.exe as
        // administrator (its exit code; Win32Exception 1223 when the prompt was declined). What is reported is what `read`
        // says afterwards, not what reg.exe said.
        public static Result Apply(Plan p, DateTime when, Func<string[]> read, Action<string> save, Func<string, int> run, out string error)
        {
            error = null;
            string arguments;
            if (!Same(read(), p.Before)) { error = "The page file settings changed while this window was open, so nothing was changed now. Check this PC again."; return Result.Failed; }
            try
            {
                arguments = RegArguments("HKLM\\" + Key, p.After);
                save(Backup(p, when));
            }
            catch (Exception e) { error = "The present settings could not be saved first, so nothing was changed: " + e.Message; return Result.Failed; }
            string why = "";
            bool declined = false;
            try
            {
                int code = run(arguments);
                if (code != 0) why = " Windows' registry tool ended with code " + code + ".";
            }
            catch (Win32Exception e) { declined = e.NativeErrorCode == 1223; why = " " + e.Message; }
            catch (Exception e) { why = " " + e.Message; }
            string[] now = read();
            if (Same(now, p.After)) return Result.Done;
            if (now == null) error = "The settings could not be read back, so it is not known whether the change was made." + why;
            else if (!Same(now, p.Before)) error = "Windows now has another setting than the one asked for: " + string.Join("; ", Clean(now)) + "." + why + " The settings before are in the saved file.";
            else if (declined) return Result.Declined;
            else error = "The page file setting is as it was: the change was not made." + why;
            return Result.Failed;
        }
    }

    // The PC as it is. Everything only reads, except RunReg.
    static class PageFileWindows
    {
        // keep: GB the caches still want on a drive ("C:").
        public static PageFile.Pc Read(Func<string, double> keep)
        {
            PageFile.Pc pc = new PageFile.Pc();
            pc.Ram = MemoryCheck.RamGb();
            pc.Files = Settings();
            pc.SystemDrive = (Environment.GetEnvironmentVariable("SystemDrive") ?? "C:").ToUpperInvariant();
            pc.Used = InUse();
            foreach (DriveInfo i in DriveInfo.GetDrives())
            {
                try
                {
                    if (i.DriveType != DriveType.Fixed || !i.IsReady) continue;
                    PageFile.Disk d = new PageFile.Disk();
                    d.Letter = i.Name.Substring(0, 2).ToUpperInvariant();
                    d.Free = i.AvailableFreeSpace / 1073741824.0;
                    d.Size = i.TotalSize / 1073741824.0;
                    d.Usable = i.DriveFormat == "NTFS" && Internal(d.Letter, d.Letter == pc.SystemDrive || pc.UsedOn(d.Letter) != null);
                    d.Ssd = Ssd(d.Letter);
                    // (Windows itself wants room on its drive: updates, temporary files.)
                    d.Keep = keep(d.Letter) + (d.Letter == pc.SystemDrive ? 15 : 5);
                    pc.Disks.Add(d);
                }
                catch (Exception) { }
            }
            return pc;
        }

        // The registry's page file entries ("path min max" in MB), null when they cannot be read.
        public static string[] Settings()
        {
            try
            {
                using (RegistryKey k = Registry.LocalMachine.OpenSubKey(PageFile.Key))
                    return k == null ? null : k.GetValue("PagingFiles", new string[0]) as string[];
            }
            catch (Exception) { return null; }
        }

        [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int what, IntPtr to, int size, out int written);

        // The page files in use with their least and most size (SystemPageFileInformationEx), null when Windows does not say.
        static List<PageFile.InUse> InUse()
        {
            const int size = 65536;
            IntPtr b = Marshal.AllocHGlobal(size);
            try
            {
                int written;
                if (NtQuerySystemInformation(144, b, size, out written) != 0) return null;
                List<PageFile.InUse> list = new List<PageFile.InUse>();
                double page = Environment.SystemPageSize / 1073741824.0;
                for (int at = 0; at + 40 <= written; )
                {
                    IntPtr e = IntPtr.Add(b, at);
                    string path = Marshal.PtrToStringUni(Marshal.ReadIntPtr(e, 24), (ushort)Marshal.ReadInt16(e, 16) / 2);
                    if (path.StartsWith(@"\??\")) path = path.Substring(4);
                    if (path.Length > 2 && path[1] == ':')
                    {
                        PageFile.InUse u = new PageFile.InUse();
                        u.Drive = path.Substring(0, 2).ToUpperInvariant();
                        u.Now = (uint)Marshal.ReadInt32(e, 4) * page;
                        u.Min = (uint)Marshal.ReadInt32(e, 32) * page;
                        u.Max = (uint)Marshal.ReadInt32(e, 36) * page;
                        list.Add(u);
                    }
                    int next = Marshal.ReadInt32(e, 0);
                    if (next <= 0) break;
                    at += next;
                }
                return list;
            }
            catch (Exception) { return null; }
            finally { Marshal.FreeHGlobal(b); }
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        static extern SafeFileHandle CreateFile(string name, uint access, uint share, IntPtr security, uint how, uint flags, IntPtr template);
        [DllImport("kernel32.dll", SetLastError = true)]
        static extern bool DeviceIoControl(SafeFileHandle h, uint code, byte[] input, int inputSize, byte[] output, int outputSize, out int written, IntPtr overlapped);

        // IOCTL_STORAGE_QUERY_PROPERTY's answer for a drive letter, null when there is none. The volume is opened without any
        // access right, which needs no administrator.
        static byte[] Query(string letter, byte property)
        {
            using (SafeFileHandle h = CreateFile(@"\\.\" + letter, 0, 3, IntPtr.Zero, 3, 0, IntPtr.Zero))
            {
                if (h.IsInvalid) return null;
                byte[] ask = new byte[12], answer = new byte[1024];
                ask[0] = property;
                int written;
                return DeviceIoControl(h, 0x2D1400, ask, ask.Length, answer, answer.Length, out written, IntPtr.Zero) && written >= 9 ? answer : null;
            }
        }

        // On a bus inside the PC (SCSI, ATA, RAID, SAS, SATA, NVMe) and not removable: no USB, SD card, network or virtual
        // disk. A drive that does not say, or Storage Spaces, counts only when Windows is or pages there already (`used`).
        static bool Internal(string letter, bool used)
        {
            byte[] a = Query(letter, 0);                    // StorageDeviceProperty
            if (a == null) return used;
            int bus = BitConverter.ToInt32(a, 28);
            if (bus == 0 || bus == 16) return used;
            return a[10] == 0 && Array.IndexOf(new int[] { 1, 3, 8, 10, 11, 17 }, bus) >= 0;
        }

        static bool Ssd(string letter)
        {
            byte[] a = Query(letter, 7);                    // StorageDeviceSeekPenaltyProperty
            return a != null && a[8] == 0;
        }

        // Runs Windows' registry tool as administrator, after Windows' own prompt, and gives its exit code.
        public static int RunReg(string arguments)
        {
            ProcessStartInfo i = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "reg.exe"), arguments);
            i.UseShellExecute = true;
            i.Verb = "runas";
            i.WindowStyle = ProcessWindowStyle.Hidden;
            i.WorkingDirectory = Environment.SystemDirectory;
            using (Process p = Process.Start(i))
            {
                if (p == null) throw new InvalidOperationException("Windows did not start its registry tool.");
                if (!p.WaitForExit(60000)) throw new InvalidOperationException("Windows' registry tool did not finish in a minute.");
                return p.ExitCode;
            }
        }
    }

    // The fix: what will change, a yes or no, then what happened. After it the caller checks the PC again.
    class PageFileForm : ScaledForm
    {
        const int W = 600, X = 26;
        readonly PageFile.Plan plan;
        readonly Label text, head;
        readonly Button go, close;
        bool busy;

        public PageFileForm(PageFile.Plan plan)
        {
            this.plan = plan;
            Text = "Foxhound: page file";
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false; ShowInTaskbar = false;
            StartPosition = FormStartPosition.CenterParent;
            BackColor = Theme.Back;
            AutoScaleMode = AutoScaleMode.None;
            head = Theme.Label(plan.Problem == null ? "Make the page file larger?" : "The launcher cannot fix this for you", Theme.Head, Theme.Text);
            head.Location = new Point(X - 2, 18);
            text = new Label();
            text.Font = Theme.Body; text.ForeColor = Theme.Text; text.UseMnemonic = false;
            text.Location = new Point(X, 64);
            text.Text = plan.Problem != null ? plan.Problem + "\n\nNothing was changed." : Offer(plan);
            text.Size = new Size(W, CheckForm.TextHeight(text.Text, text.Font, W));
            int y = text.Bottom + 18;
            go = Theme.Button("Change page file", true);
            go.Size = new Size(170, 34); go.Location = new Point(X + W - 96 - 10 - 170, y);
            go.Visible = plan.Problem == null;
            go.Click += delegate { Start(); };
            close = Theme.Button(plan.Problem == null ? "Cancel" : "Close", false);
            close.Size = new Size(96, 34); close.Location = new Point(X + W - 96, y);
            close.Click += delegate { Close(); };
            CancelButton = close;
            FormClosing += delegate(object s, FormClosingEventArgs e) { if (busy) e.Cancel = true; };
            Controls.AddRange(new Control[] { head, text, close, go });
            ActiveControl = close;
            ClientSize = new Size(W + 2 * X, y + 34 + 18);
        }

        static string Offer(PageFile.Plan p)
        {
            return "Now:  " + p.Now + "\nAfter:  " + p.Then + (p.Note.Length > 0 ? "\n" + p.Note : "") +
                string.Format("\n\nRAM and page file then come to about {0:0} GB ({1:0} GB are needed). {2} keeps about {3:0} GB free.", p.Total, PageFile.Needed, p.Drive, p.FreeAfter) +
                "\n\nWindows will ask whether its \"Registry Console Tool\" (by Microsoft Windows) may make changes. It writes this one setting; Foxhound itself does not run as administrator." +
                "\n\nThe change counts only after you restart Windows. Foxhound does not restart the PC." +
                "\n\nTo undo it later: the settings as they are now are saved first, with the steps to go back, as page-file-before-<time>.txt in %LOCALAPPDATA%\\foxhound.";
        }

        void Start()
        {
            busy = true;
            go.Enabled = close.Enabled = false;
            go.BackColor = Theme.Panel; go.ForeColor = Theme.Dim;
            head.Text = "Waiting for Windows' prompt...";
            DateTime when = DateTime.Now;
            string name = "page-file-before-" + when.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture) + ".txt";
            string dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "foxhound");
            string file = Path.Combine(dir, name);
            Thread t = new Thread(delegate()
            {
                string error;
                PageFile.Result r = PageFile.Apply(plan, when, PageFileWindows.Settings, delegate(string backup)
                {
                    Directory.CreateDirectory(dir);
                    File.WriteAllText(file, backup, new UTF8Encoding(false));
                    if (File.ReadAllText(file) != backup) throw new IOException("the saved file reads back differently");
                }, PageFileWindows.RunReg, out error);
                // (Nothing changed: nothing to go back to.)
                if (r == PageFile.Result.Declined) try { File.Delete(file); } catch (Exception) { }
                BeginInvoke((Action)delegate { Finished(r, error, name); });
            });
            t.SetApartmentState(ApartmentState.STA);
            t.IsBackground = true;
            t.Start();
        }

        public void Finished(PageFile.Result r, string error, string name)
        {
            busy = false;
            close.Enabled = true;
            close.Text = "Close";
            go.Visible = false;
            head.Text = r == PageFile.Result.Done ? "Saved. Now restart Windows" : r == PageFile.Result.Declined ? "Nothing was changed" : "The change did not work";
            text.Text = r == PageFile.Result.Done
                ? "Read back from Windows, the setting is now:  " + plan.Then + "\n\nIt counts after a restart. Save your work, then choose Restart in the Start menu: Shut down may not apply it. Until then \"Check this PC\" says that it waits for a restart." +
                  "\n\nThe settings before, with the steps to go back, are in %LOCALAPPDATA%\\foxhound\\" + name + "."
                : r == PageFile.Result.Declined
                ? "Windows' prompt was declined, so the page file setting is as it was:  " + plan.Now + "\n\nThe game can still start. \"Check this PC\" offers the fix again at any time.\n\n" + PageFile.ByHand
                : error + "\n\n" + PageFile.ByHand;
            close.Focus();
        }
    }
}
