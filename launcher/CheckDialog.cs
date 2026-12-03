// "Check this PC" and the same list before Play: what needs a look first, each with what it means for playing and
// its fix, then what is fine.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Windows.Forms;

namespace Foxhound
{
    class CheckForm : ScaledForm
    {
        const int W = 640, X = 24;

        // Shows the rows of `check` and, after the page file's fix, shows them anew. `play`: asked before Play (then true
        // means play; nothing is shown when nothing is amiss).
        public static bool Ask(IWin32Window owner, Func<List<Prereqs.Row>> check, Func<PageFile.Plan> fix, bool play)
        {
            while (true)
            {
                List<Prereqs.Row> rows = check();
                if (play && !rows.Exists(delegate(Prereqs.Row r) { return !r.Ok; })) return true;
                using (CheckForm f = new CheckForm(rows, play))
                {
                    DialogResult answer = f.ShowDialog(owner);
                    if (answer != DialogResult.Retry) return answer == DialogResult.Yes;
                }
                using (PageFileForm f = new PageFileForm(fix())) f.ShowDialog(owner);
            }
        }

        // What the list means as a whole: whether the game can be started.
        public static string Summary(List<Prereqs.Row> rows)
        {
            List<string> stops = new List<string>();
            int warnings = 0;
            foreach (Prereqs.Row r in rows)
                if (!r.Ok) { warnings++; if (r.Stops) stops.Add(r.Name); }
            if (warnings == 0) return "Everything is fine. The game can start.";
            if (stops.Count > 0) return "The game will probably not start until this is fixed: " + string.Join(", ", stops.ToArray()) + ".";
            return warnings == 1 ? "You can start the game. One warning about playing on this PC, and what to do about it:"
                : "You can start the game. " + warnings + " warnings about playing on this PC, and what to do about them:";
        }

        // The height of wrapped text in the 96-dpi units the windows are laid out in.
        public static int TextHeight(string text, Font font, int width)
        {
            float k = Scaling.Dpi / 96f;
            // (Text as a Label draws it; a little narrower and higher, for rounding.)
            Size s = TextRenderer.MeasureText(text, font, new Size((int)(width * k) - 4, int.MaxValue), TextFormatFlags.WordBreak | TextFormatFlags.TextBoxControl | TextFormatFlags.NoPrefix);
            return (int)Math.Ceiling(s.Height / k) + 4;
        }

        static Label Block(Control on, string text, Font font, Color color, int x, int y, int width)
        {
            Label l = new Label();
            l.Text = text; l.Font = font; l.ForeColor = color; l.BackColor = Color.Transparent; l.UseMnemonic = false;
            l.Location = new Point(x, y);
            l.Size = new Size(width, TextHeight(text, font, width));
            on.Controls.Add(l);
            return l;
        }

        public CheckForm(List<Prereqs.Row> rows, bool play)
        {
            Text = "Foxhound: check this PC";
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false; ShowInTaskbar = false;
            StartPosition = FormStartPosition.CenterParent;
            BackColor = Theme.Back;
            AutoScaleMode = AutoScaleMode.None;
            bool any = rows.Exists(delegate(Prereqs.Row r) { return !r.Ok; });
            Font bold = Scaling.Font("Segoe UI Semibold", 10.5f);
            Label head = Theme.Label(play ? "Before you play" : "Check this PC", Theme.Head, Theme.Text);
            head.Location = new Point(X - 2, 16);
            Controls.Add(head);
            int y = Block(this, Summary(rows), Theme.Body, any ? Theme.Text : Theme.Good, X, 56, W).Bottom + 8;

            Panel list = new Panel();
            list.BackColor = Theme.Back;
            list.Location = new Point(X, y);
            int at = 0;
            foreach (Prereqs.Row r in rows)
            {
                if (r.Ok) continue;
                Panel card = new Panel();
                card.BackColor = Theme.Panel;
                card.Location = new Point(0, at);
                Panel stripe = new Panel();
                stripe.BackColor = Theme.Accent;
                card.Controls.Add(stripe);
                const int cx = 16, cw = W - 32;
                int cy = Block(card, (r.Stops ? "Must be fixed: " : "Warning: ") + r.Name, bold, Theme.Accent, cx, 10, cw).Bottom + 2;
                cy = Block(card, r.Text, Theme.Body, Theme.Text, cx, cy, cw).Bottom + 4;
                if (r.Why.Length > 0) cy = Block(card, "What it means: " + r.Why, Theme.Body, Theme.Text, cx, cy, cw).Bottom + 4;
                if (r.Fix.Length > 0) cy = Block(card, "Fix: " + r.Fix, Theme.Body, Theme.Text, cx, cy, cw).Bottom + 4;
                if (r.PageFileFix)
                {
                    Button fix = Theme.Button("Fix page file...", true);
                    fix.Location = new Point(cx + 2, cy + 4); fix.Size = new Size(150, 32);
                    fix.Click += delegate { DialogResult = DialogResult.Retry; };
                    card.Controls.Add(fix);
                    cy = fix.Bottom + 4;
                }
                card.Size = new Size(W, cy + 8);
                stripe.Location = new Point(0, 0); stripe.Size = new Size(4, card.Height);
                list.Controls.Add(card);
                at = card.Bottom + 10;
            }
            if (any) at = Block(list, "Fine on this PC", bold, Theme.Good, 0, at + 2, W).Bottom + 2;
            foreach (Prereqs.Row r in rows)
            {
                if (!r.Ok) continue;
                int name = Block(list, r.Name, Theme.Small, Theme.Good, 0, at, 112).Bottom;
                at = Math.Max(name, Block(list, r.Text, Theme.Small, Theme.Dim, 114, at, W - 114).Bottom) + 1;
            }
            // What does not fit on the screen is reached by scrolling the list; the buttons stay in sight.
            float k = Scaling.Dpi / 96f;
            int most = Math.Max(160, (int)(Screen.PrimaryScreen.WorkingArea.Height / k) - y - 110);
            bool scroll = at > most;
            list.Size = new Size(scroll ? W + 20 : W, Math.Min(at, most));
            list.AutoScroll = scroll;
            Controls.Add(list);
            y = list.Bottom + 14;

            Button copy = Theme.Button("Copy text", false);
            copy.Location = new Point(X, y); copy.Size = new Size(96, 34);
            copy.Click += delegate { try { Clipboard.SetText(Prereqs.Text(rows)); copy.Text = "Copied"; } catch (Exception) { } };
            Button close = Theme.Button(play ? "Back" : "Close", !any);
            close.Size = new Size(96, 34); close.Location = new Point(X + W - 96, y);
            close.Click += delegate { Close(); };
            Controls.AddRange(new Control[] { close, copy });
            if (play)
            {
                bool stops = rows.Exists(delegate(Prereqs.Row r) { return !r.Ok && r.Stops; });
                Button go = Theme.Button(stops ? "Try anyway" : "Play anyway", false);
                go.Size = new Size(120, 34); go.Location = new Point(X + W - 96 - 10 - 120, y);
                go.Click += delegate { DialogResult = DialogResult.Yes; };
                Controls.Add(go);
            }
            CancelButton = close;
            ActiveControl = close;
            ClientSize = new Size(W + 2 * X, y + 34 + 16);
        }
    }
}
