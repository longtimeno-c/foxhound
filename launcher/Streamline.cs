// NVIDIA's Streamline SDK (DLSS, Frame Generation) downloaded for the player, once they accept NVIDIA's licence.
//
// NVIDIA's licence does not let foxhound ship Streamline, so the launcher fetches NVIDIA's own release when asked
// (the "Download from NVIDIA..." button of the Streamline folder row) and goes online for nothing else. The same
// release and checks as scripts\setup.ps1:
//  - the zip of release v2.14.16 from github.com/NVIDIA-RTX/Streamline, over HTTPS;
//  - its SHA-256 must start with the prefix below. The full digest GitHub's release API gives for the asset is
//    used only when it starts with that prefix too; then the whole hash must equal it;
//  - unpacked into a folder of its own beside the destination (entries that would land outside it are refused);
//  - every DLL of its bin\x64 must carry a valid Authenticode signature (checked offline) whose signer is
//    CN=NVIDIA Corporation. victory.exe checks the signature again before it loads one;
//  - only then is the folder moved to %LOCALAPPDATA%\foxhound\streamline-sdk-v2.14.16.
// On any failure or a cancel the partial zip and folder are deleted. Nothing downloaded is ever run.
// A fresh implementation of the idea in Leila's launcher (docs: the Leila launcher report), not its code.
using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.IO.Compression;
using System.Net;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Forms;

namespace Foxhound
{
    static class StreamlineFetch
    {
        public const string Version = "2.14.16";
        public const string ZipName = "streamline-sdk-v" + Version + ".zip";
        public const string Url = "https://github.com/NVIDIA-RTX/Streamline/releases/download/v" + Version + "/" + ZipName;
        public const string ApiUrl = "https://api.github.com/repos/NVIDIA-RTX/Streamline/releases/tags/v" + Version;
        public const string ShaPrefix = "32041e51db0c";
        public const string Licence = "https://github.com/NVIDIA-RTX/Streamline/blob/main/license.txt";
        // Far above the release's ~280 MB zip and its unpacked size: a bound for a wrong or hostile answer.
        const long MaxZip = 1L << 30, MaxUnpacked = 3L << 30;

        public static string DefaultRoot { get { return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "foxhound"); } }

        public static string Destination(string root) { return Path.Combine(root, "streamline-sdk-v" + Version); }

        public class Failed : Exception { public Failed(string why) : base(why) { } }

        // report(stage, done, total): total <= 0 when the end is not known. Returns the bin\x64 folder.
        public static string Fetch(string root, Action<string, long, long> report, Func<bool> cancelled)
        {
            string dest = Destination(root);
            string have = CheckedBin(dest);
            if (have != null) return have;
            if (Directory.Exists(dest) && Directory.GetFileSystemEntries(dest).Length > 0)
                throw new Failed(dest + " is there already but holds no Streamline whose DLLs are all signed by NVIDIA. Delete that folder, then try again.");
            Directory.CreateDirectory(root);
            string zip = Path.Combine(root, ZipName + ".part");
            string temp = dest + ".part";
            bool ok = false;
            try
            {
                Delete(zip); Delete(temp);
                ServicePointManager.SecurityProtocol |= (SecurityProtocolType)3072;   // TLS 1.2
                report("Asking GitHub for the release's checksum", -1, 0);
                string full = ReleaseDigest(cancelled);
                string sha = Download(zip, report, cancelled);
                if (!sha.StartsWith(ShaPrefix, StringComparison.Ordinal))
                    throw new Failed("The download's SHA-256 (" + sha.Substring(0, 12) + "...) is not the release's (" + ShaPrefix + "...). It was deleted.");
                if (full != null && sha != full)
                    throw new Failed("The download's SHA-256 (" + sha.Substring(0, 12) + "...) differs from the full digest GitHub gives for the release. It was deleted.");
                Unpack(zip, temp, report, cancelled);
                Delete(zip);
                report("Checking NVIDIA's signatures", -1, 0);
                string bin = FindBin(temp);
                if (bin == null) throw new Failed("The zip holds no bin\\x64\\sl.interposer.dll.");
                string bad = BadSignatures(bin);
                if (bad.Length > 0) throw new Failed("DLLs not validly signed by NVIDIA: " + bad);
                string rel = bin.Substring(temp.Length).TrimStart(Path.DirectorySeparatorChar);
                Delete(dest);
                Directory.Move(temp, dest);
                ok = true;
                return Path.Combine(dest, rel);
            }
            catch (Failed) { throw; }
            catch (Exception e) { throw new Failed(e.Message); }
            finally
            {
                if (!ok) { TryDelete(zip); TryDelete(temp); }
            }
        }

        // A folder that already holds a Streamline whose bin\x64 DLLs pass the check: its bin\x64, else null.
        public static string CheckedBin(string dir)
        {
            try
            {
                if (!Directory.Exists(dir)) return null;
                string bin = FindBin(dir);
                return bin != null && BadSignatures(bin).Length == 0 ? bin : null;
            }
            catch (Exception) { return null; }
        }

        static string FindBin(string dir)
        {
            foreach (string f in Directory.GetFiles(dir, "sl.interposer.dll", SearchOption.AllDirectories))
            {
                string d = Path.GetDirectoryName(f);
                if (d.EndsWith("\\bin\\x64", StringComparison.OrdinalIgnoreCase)) return d;
            }
            return null;
        }

        static HttpWebRequest Request(string url)
        {
            HttpWebRequest r = (HttpWebRequest)WebRequest.Create(url);
            r.UserAgent = "foxhound-launcher";
            r.AllowAutoRedirect = true;
            r.Timeout = 30000; r.ReadWriteTimeout = 60000;
            return r;
        }

        // The asset's full SHA-256 from the release API, when it answers and its digest starts with the pinned
        // prefix; null otherwise (the prefix alone is then checked).
        static string ReleaseDigest(Func<bool> cancelled)
        {
            try
            {
                HttpWebRequest r = Request(ApiUrl);
                r.Accept = "application/vnd.github+json";
                string json;
                using (WebResponse w = r.GetResponse())
                using (StreamReader s = new StreamReader(w.GetResponseStream(), Encoding.UTF8))
                    json = s.ReadToEnd();
                if (cancelled()) throw new Failed("Cancelled.");
                // (the asset's "digest" follows its "name", after the uploader's object)
                Match m = Regex.Match(json, "\"name\"\\s*:\\s*\"" + Regex.Escape(ZipName) + "\".*?\"digest\"\\s*:\\s*\"sha256:([0-9a-f]{64})\"", RegexOptions.Singleline);
                return m.Success && m.Groups[1].Value.StartsWith(ShaPrefix, StringComparison.Ordinal) ? m.Groups[1].Value : null;
            }
            catch (Failed) { throw; }
            catch (Exception) { return null; }
        }

        // Downloads to `path`; returns the lowercase SHA-256.
        static string Download(string path, Action<string, long, long> report, Func<bool> cancelled)
        {
            HttpWebRequest r = Request(Url);
            using (HttpWebResponse w = (HttpWebResponse)r.GetResponse())
            {
                if (w.ResponseUri.Scheme != Uri.UriSchemeHttps) throw new Failed("GitHub sent the download to a page that is not HTTPS.");
                long total = w.ContentLength;
                if (total > MaxZip) throw new Failed("The download is far larger than the release's zip.");
                using (Stream s = w.GetResponseStream())
                using (FileStream f = new FileStream(path, FileMode.CreateNew, FileAccess.Write))
                using (SHA256 h = SHA256.Create())
                {
                    byte[] buf = new byte[1 << 16];
                    long done = 0;
                    int n;
                    while ((n = s.Read(buf, 0, buf.Length)) > 0)
                    {
                        if (cancelled()) throw new Failed("Cancelled.");
                        done += n;
                        if (done > MaxZip) throw new Failed("The download is far larger than the release's zip.");
                        f.Write(buf, 0, n);
                        h.TransformBlock(buf, 0, n, null, 0);
                        report("Downloading " + ZipName, done, total);
                    }
                    if (total > 0 && done != total) throw new Failed("The download ended early (" + done + " of " + total + " bytes).");
                    h.TransformFinalBlock(buf, 0, 0);
                    StringBuilder hex = new StringBuilder(64);
                    foreach (byte b in h.Hash) hex.Append(b.ToString("x2"));
                    return hex.ToString();
                }
            }
        }

        static void Unpack(string zip, string temp, Action<string, long, long> report, Func<bool> cancelled)
        {
            string top = Path.GetFullPath(temp) + Path.DirectorySeparatorChar;
            Directory.CreateDirectory(temp);
            using (ZipArchive a = ZipFile.OpenRead(zip))
            {
                long sum = 0;
                foreach (ZipArchiveEntry e in a.Entries) sum += e.Length;
                if (sum > MaxUnpacked) throw new Failed("The zip unpacks to far more than the release does.");
                long done = 0;
                foreach (ZipArchiveEntry e in a.Entries)
                {
                    if (cancelled()) throw new Failed("Cancelled.");
                    string to = Path.GetFullPath(Path.Combine(temp, e.FullName));
                    if (!to.StartsWith(top, StringComparison.OrdinalIgnoreCase)) throw new Failed("The zip has an entry outside its folder (" + e.FullName + ").");
                    if (e.Name.Length == 0) { Directory.CreateDirectory(to); continue; }
                    Directory.CreateDirectory(Path.GetDirectoryName(to));
                    e.ExtractToFile(to, false);
                    done += e.Length;
                    report("Unpacking", done, sum);
                }
            }
        }

        // The DLLs of `bin` (not below it) whose signature is not valid or not NVIDIA's, as one line; "" when all pass.
        public static string BadSignatures(string bin)
        {
            StringBuilder bad = new StringBuilder();
            foreach (string dll in Directory.GetFiles(bin, "*.dll", SearchOption.TopDirectoryOnly))
            {
                string why = SignatureProblem(dll);
                if (why != null) bad.Append(bad.Length > 0 ? "; " : "").Append(Path.GetFileName(dll)).Append(" (").Append(why).Append(")");
            }
            return bad.ToString();
        }

        // null when `path` has a valid Authenticode signature (checked without going online, as victory.exe
        // does) whose signer is NVIDIA Corporation; else why not.
        static string SignatureProblem(string path)
        {
            int code = Trust.Verify(path);
            if (code != 0) return "signature not valid, 0x" + code.ToString("x8");
            try
            {
                string subject = new X509Certificate2(X509Certificate.CreateFromSignedFile(path)).Subject;
                return subject.StartsWith("CN=NVIDIA Corporation,", StringComparison.Ordinal) ? null : "signed by " + subject;
            }
            catch (CryptographicException) { return "no signer certificate"; }
        }

        static class Trust
        {
            [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
            struct FileInfo
            {
                public uint cbStruct;
                public string pcwszFilePath;
                public IntPtr hFile;
                public IntPtr pgKnownSubject;
            }

            [StructLayout(LayoutKind.Sequential)]
            struct Data
            {
                public uint cbStruct;
                public IntPtr pPolicyCallbackData, pSIPClientData;
                public uint dwUIChoice, fdwRevocationChecks, dwUnionChoice;
                public IntPtr pFile;
                public uint dwStateAction;
                public IntPtr hWVTStateData, pwszURLReference;
                public uint dwProvFlags, dwUIContext;
                public IntPtr pSignatureSettings;
            }

            [DllImport("wintrust.dll", CharSet = CharSet.Unicode)]
            static extern int WinVerifyTrust(IntPtr hwnd, ref Guid action, ref Data data);

            static Guid genericVerifyV2 = new Guid("00AAC56B-CD44-11d0-8CC2-00C04FC295EE");

            public static int Verify(string path)
            {
                FileInfo file = new FileInfo();
                file.cbStruct = (uint)Marshal.SizeOf(typeof(FileInfo));
                file.pcwszFilePath = path;
                IntPtr pFile = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(FileInfo)));
                try
                {
                    Marshal.StructureToPtr(file, pFile, false);
                    Data d = new Data();
                    d.cbStruct = (uint)Marshal.SizeOf(typeof(Data));
                    d.dwUIChoice = 2;                   // WTD_UI_NONE
                    d.fdwRevocationChecks = 0;          // WTD_REVOKE_NONE
                    d.dwUnionChoice = 1;                // WTD_CHOICE_FILE
                    d.pFile = pFile;
                    d.dwStateAction = 1;                // WTD_STATEACTION_VERIFY
                    d.dwProvFlags = 0x1000 | 0x10;      // WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE
                    int code = WinVerifyTrust(IntPtr.Zero, ref genericVerifyV2, ref d);
                    d.dwStateAction = 2;                // WTD_STATEACTION_CLOSE
                    WinVerifyTrust(IntPtr.Zero, ref genericVerifyV2, ref d);
                    return code;
                }
                finally
                {
                    Marshal.DestroyStructure(pFile, typeof(FileInfo));
                    Marshal.FreeHGlobal(pFile);
                }
            }
        }

        static void Delete(string path)
        {
            if (File.Exists(path)) File.Delete(path);
            else if (Directory.Exists(path)) Directory.Delete(path, true);
        }

        static void TryDelete(string path)
        {
            try { Delete(path); } catch (Exception) { }
        }
    }

    // The licence prompt and the download's progress. DialogResult.OK with Bin set when Streamline is in place.
    class StreamlineForm : ScaledForm
    {
        public string Bin;
        readonly string root;
        readonly CheckBox accept;
        readonly Button go, close;
        readonly ProgressBar bar;
        readonly Label stage;
        Thread worker;
        volatile bool cancel;

        public StreamlineForm(string root)
        {
            this.root = root;
            Text = "Foxhound: NVIDIA Streamline";
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false;
            StartPosition = FormStartPosition.CenterParent;
            BackColor = Theme.Back;
            AutoScaleMode = AutoScaleMode.None;
            ClientSize = new Size(580, 360);
            Label head = Theme.Label("DLSS and Frame Generation", Theme.Head, Theme.Text);
            head.Location = new Point(24, 18);
            Label text = new Label();
            text.Font = Theme.Body; text.ForeColor = Theme.Text;
            text.Location = new Point(26, 64); text.Size = new Size(530, 140);
            text.Text = "They need NVIDIA's Streamline SDK, which NVIDIA's licence does not let Foxhound ship. The launcher can download NVIDIA's own release " + StreamlineFetch.Version +
                " (about 280 MB) from github.com/NVIDIA-RTX/Streamline into\n" + StreamlineFetch.Destination(root) +
                "\nand set it as the Streamline folder. The zip's checksum and NVIDIA's signature on every DLL are checked first; nothing in it is run by the launcher.";
            LinkLabel link = new LinkLabel();
            link.Text = "NVIDIA RTX SDKs licence (opens in the browser)";
            link.Font = Theme.Body; link.AutoSize = true; link.Location = new Point(26, 208);
            link.LinkColor = Theme.Accent; link.ActiveLinkColor = Theme.Accent; link.VisitedLinkColor = Theme.Accent;
            link.LinkClicked += delegate { try { Process.Start(StreamlineFetch.Licence); } catch (Exception) { } };
            accept = new CheckBox();
            accept.Text = "I accept NVIDIA's licence"; accept.Font = Theme.Body; accept.ForeColor = Theme.Text; accept.AutoSize = true;
            accept.Location = new Point(26, 236);
            bar = new ProgressBar();
            bar.Location = new Point(26, 268); bar.Size = new Size(530, 14);
            bar.Visible = false;
            stage = Theme.Label("", Theme.Small, Theme.Dim);
            stage.Location = new Point(26, 288);
            go = Theme.Button("Download from NVIDIA", true);
            go.Location = new Point(250, 314); go.Size = new Size(200, 34);
            Ready(false);
            close = Theme.Button("Cancel", false);
            close.Location = new Point(460, 314); close.Size = new Size(96, 34);
            accept.CheckedChanged += delegate { Ready(accept.Checked && worker == null); };
            go.Click += delegate { Start(); };
            close.Click += delegate { if (worker != null) { cancel = true; close.Enabled = false; stage.Text = "Cancelling..."; } else Close(); };
            FormClosing += delegate(object s, FormClosingEventArgs e) { if (worker != null) { cancel = true; e.Cancel = true; } };
            Controls.AddRange(new Control[] { head, text, link, accept, bar, stage, go, close });
        }

        // The download button: orange only while it can be pressed (the licence ticked, nothing running).
        void Ready(bool can)
        {
            go.Enabled = can;
            go.BackColor = can ? Theme.Accent : Theme.Panel;
            go.ForeColor = can ? Color.Black : Theme.Dim;
        }

        void Start()
        {
            if (!accept.Checked) return;
            Ready(false); accept.Enabled = false;
            bar.Visible = true; bar.Style = ProgressBarStyle.Marquee;
            cancel = false;
            worker = new Thread(Work);
            worker.IsBackground = true;
            worker.Start();
        }

        void Work()
        {
            string bin = null, error = null;
            long last = 0;
            try
            {
                bin = StreamlineFetch.Fetch(root, delegate(string what, long done, long total)
                {
                    long now = Environment.TickCount;
                    if (total > 0 && done < total && now - last < 100) return;
                    last = now;
                    BeginInvoke((Action)delegate { Progress(what, done, total); });
                }, delegate { return cancel; });
            }
            catch (StreamlineFetch.Failed e) { error = e.Message; }
            BeginInvoke((Action)delegate { Done(bin, error); });
        }

        void Progress(string what, long done, long total)
        {
            if (total > 0)
            {
                bar.Style = ProgressBarStyle.Continuous;
                bar.Maximum = 1000; bar.Value = (int)Math.Min(1000, done * 1000 / total);
                stage.Text = what + ": " + (done >> 20) + " of " + (total >> 20) + " MB";
            }
            else { bar.Style = ProgressBarStyle.Marquee; stage.Text = what; }
        }

        void Done(string bin, string error)
        {
            worker = null;
            bar.Visible = false;
            close.Enabled = true;
            if (bin != null)
            {
                Bin = bin;
                DialogResult = DialogResult.OK;
                Close();
                return;
            }
            stage.Text = "";
            close.Text = "Close";
            accept.Enabled = true; Ready(accept.Checked);
            go.Text = "Try again";
            MessageBox.Show(this, "Streamline was not set up: " + error + "\n\nThe partial download was deleted.", "Foxhound", MessageBoxButtons.OK, MessageBoxIcon.Warning);
        }
    }
}
