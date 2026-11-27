// X2Win launcher: one source, two programs (scripts\build-launcher.ps1).
//   X2Win Launcher.exe  the menu: play, settings, add to Steam, setup and update
//   Play GTA VI.exe     (built with /define:DIRECT) starts the game with the saved settings, no menu
// Written for the C# compiler every Windows has (.NET Framework 4, C# 5):
// no string interpolation, no expression-bodied members, no ?. operator.
// Nothing of the game is in this file: the pictures are made at build time
// from the player's own copy (launcher\art, git-ignored).
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Text;
using System.IO;
using System.Linq;
using System.Net;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

namespace X2Win
{
    static class Paths
    {
        public static readonly string Root = AppDomain.CurrentDomain.BaseDirectory.TrimEnd('\\');
        public static readonly string Ini = Path.Combine(Root, "launcher.ini");
        public static readonly string Art = Path.Combine(Root, "launcher", "art");
        public static readonly string Logs = Path.Combine(Root, "logs");
        public static readonly string Play = Path.Combine(Root, "scripts", "play.ps1");
        public static readonly string Setup = Path.Combine(Root, "scripts", "setup.ps1");
        public static readonly string Detect = Path.Combine(Root, "scripts", "detect.ps1");
        public static readonly string LauncherExe = Path.Combine(Root, "X2Win Launcher.exe");
        public static readonly string DirectExe = Path.Combine(Root, "Play GTA VI.exe");
        public static string ArtFile(string name) { return Path.Combine(Art, name); }
    }

    // launcher.ini: key=value lines, read by scripts\play.ps1 too.
    class Settings
    {
        public readonly SortedDictionary<string, string> Values = new SortedDictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        public string this[string key]
        {
            get { string v; return Values.TryGetValue(key, out v) ? v : ""; }
            set { if (string.IsNullOrEmpty(value)) Values.Remove(key); else Values[key] = value; }
        }

        public static Settings Load()
        {
            var s = new Settings();
            if (File.Exists(Paths.Ini))
            {
                foreach (var line in File.ReadAllLines(Paths.Ini))
                {
                    var t = line.Trim();
                    if (t.Length == 0 || t.StartsWith("#")) continue;
                    int eq = t.IndexOf('=');
                    if (eq > 0) s.Values[t.Substring(0, eq).Trim()] = t.Substring(eq + 1).Trim();
                }
            }
            return s;
        }

        public void Save()
        {
            var sb = new StringBuilder();
            sb.AppendLine("# X2Win launcher settings (scripts\\play.ps1 -SettingsFile reads them).");
            sb.AppendLine("# Mode=auto: play.ps1 picks the settings for this PC; VICTORY_* lines below win over them.");
            foreach (var kv in Values) sb.AppendLine(kv.Key + "=" + kv.Value);
            File.WriteAllText(Paths.Ini, sb.ToString());
        }

        public bool Custom { get { return this["Mode"] == "custom"; } }

        // The game's executable: saved, or found from victory.toml's game_dir.
        public string GameExe()
        {
            var exe = this["GameExe"];
            if (exe.Length > 0 && File.Exists(exe)) return exe;
            var toml = Path.Combine(Paths.Root, "victory.toml");
            if (File.Exists(toml))
            {
                foreach (var line in File.ReadAllLines(toml))
                {
                    var t = line.Trim();
                    if (!t.StartsWith("game_dir")) continue;
                    int q1 = t.IndexOfAny(new[] { '\'', '"' });
                    int q2 = q1 >= 0 ? t.IndexOf(t[q1], q1 + 1) : -1;
                    if (q1 < 0 || q2 < 0) continue;
                    var guess = Path.Combine(t.Substring(q1 + 1, q2 - q1 - 1), "game_scarlett_master.exe");
                    if (File.Exists(guess)) return guess;
                }
            }
            return "";
        }
    }

    // What scripts\detect.ps1 found and recommends.
    class Detected
    {
        public string Gpu = "", Vendor = "", VramGB = "", RamGB = "";
        public readonly List<string> Cards = new List<string>();
        public readonly SortedDictionary<string, string> Auto = new SortedDictionary<string, string>(StringComparer.OrdinalIgnoreCase);

        public static Detected Run()
        {
            var d = new Detected();
            try
            {
                var psi = new ProcessStartInfo("powershell.exe", "-NoProfile -ExecutionPolicy Bypass -File \"" + Paths.Detect + "\"");
                psi.UseShellExecute = false; psi.CreateNoWindow = true; psi.RedirectStandardOutput = true;
                using (var p = Process.Start(psi))
                {
                    string line;
                    while ((line = p.StandardOutput.ReadLine()) != null)
                    {
                        int eq = line.IndexOf('=');
                        if (eq <= 0) continue;
                        string k = line.Substring(0, eq), v = line.Substring(eq + 1);
                        if (k == "GPU") d.Gpu = v;
                        else if (k == "VENDOR") d.Vendor = v;
                        else if (k == "VRAM_GB") d.VramGB = v;
                        else if (k == "RAM_GB") d.RamGB = v;
                        else if (k == "CARD") d.Cards.Add(v);
                        else if (k != "CORES") d.Auto[k] = v;
                    }
                    p.WaitForExit(15000);
                }
            }
            catch (Exception) { }
            return d;
        }

        public string Summary()
        {
            if (Gpu.Length == 0) return "Detecting your PC...";
            return Gpu + " (" + VramGB + " GB)  |  " + RamGB + " GB RAM";
        }

        public string Recommendation()
        {
            string console;
            Auto.TryGetValue("Console", out console);
            string ports = string.Join(", ", Auto.Keys.Where(k => k.StartsWith("VICTORY_PORT_")).Select(k => k.Substring(13).ToLowerInvariant()).ToArray());
            return (Vendor == "nvidia" ? "NVIDIA tuning" : Vendor == "amd" ? "AMD tuning" : "Standard tuning")
                + ", " + (console == "series-s" ? "Series S profile (1080p, less memory)" : "Series X profile (sharper)")
                + (ports.Length > 0 ? ", renderer patches: " + ports : "");
        }
    }

    static class Game
    {
        // Starts the game through play.ps1 with the saved settings; returns
        // the process (the PowerShell that waits for the game) or null.
        public static Process Start(Settings s, IWin32Window owner)
        {
            var exe = s.GameExe();
            if (exe.Length == 0)
            {
                MessageBox.Show(owner, "Your game's game_scarlett_master.exe was not found.\n\nOpen Settings and choose it, or run Setup.", "X2Win", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return null;
            }
            var build = s["Build"].Length > 0 ? s["Build"] : "diag";
            if (!File.Exists(Path.Combine(Paths.Root, "target", build, "victory.exe")))
            {
                MessageBox.Show(owner, "The emulator is not built yet (target\\" + build + "\\victory.exe).\n\nRun Setup first.", "X2Win", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return null;
            }
            s["GameExe"] = exe;
            s.Save();
            Directory.CreateDirectory(Paths.Logs);
            var log = Path.Combine(Paths.Logs, DateTime.Now.ToString("yyyyMMdd-HHmmss") + ".log");
            var args = "-NoProfile -ExecutionPolicy Bypass -File \"" + Paths.Play + "\" -SettingsFile \"" + Paths.Ini + "\" -Log \"" + log + "\"";
            var psi = new ProcessStartInfo("powershell.exe", args);
            psi.UseShellExecute = false; psi.CreateNoWindow = true; psi.WorkingDirectory = Paths.Root;
            return Process.Start(psi);
        }
    }

    static class Program
    {
        [STAThread]
        static void Main(string[] args)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
#if DIRECT
            var p = Game.Start(Settings.Load(), null);
            if (p != null) p.WaitForExit();
#else
            // For checking the look without a screen capture:
            // "X2Win Launcher.exe" --screenshot <file.png> [settings]
            if (args.Length >= 2 && args[0] == "--screenshot")
            {
                var form = new MainForm();
                form.StartPosition = FormStartPosition.Manual;
                form.Location = new Point(-4000, -4000);
                form.Shown += (s, e) =>
                {
                    var timer = new System.Windows.Forms.Timer { Interval = 8000 };
                    timer.Tick += (s2, e2) =>
                    {
                        timer.Stop();
                        if (args.Length >= 3 && args[2] == "settings") form.OpenSettings();
                        Application.DoEvents();
                        using (var bmp = new Bitmap(form.Width, form.Height))
                        {
                            form.DrawToBitmap(bmp, new Rectangle(0, 0, form.Width, form.Height));
                            bmp.Save(args[1]);
                        }
                        form.Close();
                    };
                    timer.Start();
                };
                Application.Run(form);
                return;
            }
            Application.Run(new MainForm());
#endif
        }
    }

    // ---- Look ---------------------------------------------------------------

    static class Theme
    {
        public static readonly Color Pink = Color.FromArgb(255, 46, 136);
        public static readonly Color Orange = Color.FromArgb(255, 138, 61);
        public static readonly Color Purple = Color.FromArgb(123, 47, 247);
        public static readonly Color Night = Color.FromArgb(18, 8, 32);
        public static readonly Color Panel = Color.FromArgb(225, 20, 10, 36);
        public static readonly Color Text = Color.FromArgb(245, 240, 255);
        public static readonly Color Dim = Color.FromArgb(190, 175, 215);

        public static Font Font(float size, FontStyle style)
        {
            return new Font("Segoe UI", size, style, GraphicsUnit.Point);
        }

        public static Font Heavy(float size)
        {
            foreach (var family in FontFamily.Families)
                if (family.Name == "Segoe UI Black") return new Font(family, size, FontStyle.Regular, GraphicsUnit.Point);
            return new Font("Segoe UI", size, FontStyle.Bold, GraphicsUnit.Point);
        }

        public static GraphicsPath Rounded(Rectangle r, int radius)
        {
            var path = new GraphicsPath();
            int d = radius * 2;
            path.AddArc(r.X, r.Y, d, d, 180, 90);
            path.AddArc(r.Right - d, r.Y, d, d, 270, 90);
            path.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
            path.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
            path.CloseFigure();
            return path;
        }

        public static Image LoadImage(string name)
        {
            var file = Paths.ArtFile(name);
            if (!File.Exists(file)) return null;
            // Read into memory so the file is not held open.
            return Image.FromStream(new MemoryStream(File.ReadAllBytes(file)));
        }
    }

    // A button drawn in the Vice City colours.
    class NeonButton : Control
    {
        public bool Primary;
        bool hover, down;

        public NeonButton(string text, bool primary)
        {
            Text = text; Primary = primary;
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint | ControlStyles.SupportsTransparentBackColor | ControlStyles.ResizeRedraw, true);
            BackColor = Color.Transparent;
            Cursor = Cursors.Hand;
            Font = primary ? Theme.Heavy(20) : Theme.Font(11, FontStyle.Bold);
            ForeColor = Theme.Text;
        }

        protected override void OnMouseEnter(EventArgs e) { hover = true; Invalidate(); base.OnMouseEnter(e); }
        protected override void OnMouseLeave(EventArgs e) { hover = false; down = false; Invalidate(); base.OnMouseLeave(e); }
        protected override void OnMouseDown(MouseEventArgs e) { down = true; Invalidate(); base.OnMouseDown(e); }
        protected override void OnMouseUp(MouseEventArgs e) { down = false; Invalidate(); base.OnMouseUp(e); }
        protected override void OnEnabledChanged(EventArgs e) { Invalidate(); base.OnEnabledChanged(e); }

        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.TextRenderingHint = TextRenderingHint.AntiAliasGridFit;
            var r = new Rectangle(1, 1, Width - 3, Height - 3);
            using (var path = Theme.Rounded(r, Height / 4))
            {
                if (Primary)
                {
                    var a = Enabled ? Theme.Pink : Color.FromArgb(90, 80, 100);
                    var b = Enabled ? Theme.Orange : Color.FromArgb(110, 100, 120);
                    if (hover && Enabled) { a = ControlPaint.Light(a, 0.25f); b = ControlPaint.Light(b, 0.25f); }
                    if (down) { a = ControlPaint.Dark(a, 0.05f); b = ControlPaint.Dark(b, 0.05f); }
                    using (var brush = new LinearGradientBrush(r, a, b, LinearGradientMode.Horizontal)) g.FillPath(brush, path);
                    using (var glow = new Pen(Color.FromArgb(hover ? 200 : 120, 255, 220, 240), 1.5f)) g.DrawPath(glow, path);
                }
                else
                {
                    using (var fill = new SolidBrush(Color.FromArgb(hover ? 150 : 95, 40, 20, 70))) g.FillPath(fill, path);
                    using (var brush = new LinearGradientBrush(r, Theme.Pink, Theme.Purple, LinearGradientMode.Horizontal))
                    using (var pen = new Pen(brush, hover ? 2.2f : 1.4f)) g.DrawPath(pen, path);
                }
            }
            TextRenderer.DrawText(g, Text, Font, r, Enabled ? ForeColor : Theme.Dim,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis | TextFormatFlags.NoPrefix);
        }
    }

    // A panel that paints a translucent rounded card over what is behind it.
    class Card : Panel
    {
        public Card()
        {
            SetStyle(ControlStyles.SupportsTransparentBackColor | ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint | ControlStyles.UserPaint, true);
            BackColor = Color.Transparent;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            using (var path = Theme.Rounded(new Rectangle(0, 0, Width - 1, Height - 1), 14))
            using (var brush = new SolidBrush(Theme.Panel))
            using (var pen = new Pen(Color.FromArgb(90, Theme.Pink), 1f))
            {
                e.Graphics.FillPath(brush, path);
                e.Graphics.DrawPath(pen, path);
            }
            base.OnPaint(e);
        }
    }

    // ---- The menu -----------------------------------------------------------

    class MainForm : Form
    {
        [DllImport("user32.dll")] static extern bool ReleaseCapture();
        [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, int msg, int w, int l);

        Settings settings = Settings.Load();
        Detected detected = new Detected();
        Image background, logo;
        Panel home, settingsPage;
        Label hardware, status, recommendation;
        NeonButton play;
        Process running;

        public MainForm()
        {
            Text = "X2Win - GTA VI";
            FormBorderStyle = FormBorderStyle.None;
            StartPosition = FormStartPosition.CenterScreen;
            ClientSize = new Size(1180, 680);
            BackColor = Theme.Night;
            DoubleBuffered = true;
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch (Exception) { }
            background = Theme.LoadImage("background.png");
            logo = Theme.LoadImage("logo.png");
            BuildTitleBar();
            BuildHome();
            BuildSettings();
            ShowPage(home);
            MouseDown += Drag;
            var t = new Thread(() =>
            {
                var d = Detected.Run();
                try { BeginInvoke(new Action(() => { detected = d; OnDetected(); })); } catch (Exception) { }
            });
            t.IsBackground = true;
            t.Start();
        }

        void Drag(object sender, MouseEventArgs e)
        {
            if (e.Button != MouseButtons.Left) return;
            ReleaseCapture();
            SendMessage(Handle, 0xA1, 2, 0); // WM_NCLBUTTONDOWN on the caption
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            var g = e.Graphics;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            if (background != null)
            {
                // The picture fills the height, shifted right so its middle
                // (the logo) stands beside the menu.
                float scale = (float)ClientSize.Height / background.Height;
                int w = (int)(background.Width * scale);
                int x = ClientSize.Width - w + 120;
                g.DrawImage(background, new Rectangle(x, 0, w, ClientSize.Height));
            }
            // Darker towards the left, where the menu is.
            using (var solid = new SolidBrush(Color.FromArgb(235, Theme.Night)))
                g.FillRectangle(solid, 0, 0, 460, ClientSize.Height);
            var left = new Rectangle(459, 0, 360, ClientSize.Height);
            using (var brush = new LinearGradientBrush(left, Color.FromArgb(235, Theme.Night), Color.FromArgb(0, Theme.Night), LinearGradientMode.Horizontal))
                g.FillRectangle(brush, left);
            using (var bottom = new LinearGradientBrush(new Rectangle(0, ClientSize.Height - 140, ClientSize.Width, 140), Color.FromArgb(0, Theme.Night), Color.FromArgb(220, Theme.Night), LinearGradientMode.Vertical))
                g.FillRectangle(bottom, 0, ClientSize.Height - 139, ClientSize.Width, 139);
            // A thin neon line along the top.
            using (var line = new LinearGradientBrush(new Rectangle(0, 0, ClientSize.Width, 3), Theme.Pink, Theme.Purple, LinearGradientMode.Horizontal))
                g.FillRectangle(line, 0, 0, ClientSize.Width, 3);
            base.OnPaint(e);
        }

        void BuildTitleBar()
        {
            var brand = new Label { Text = "X2WIN", Font = Theme.Heavy(12), ForeColor = Theme.Pink, BackColor = Color.Transparent, AutoSize = true, Location = new Point(22, 14) };
            brand.MouseDown += Drag;
            Controls.Add(brand);
            var close = new NeonButton("X", false) { Size = new Size(38, 30), Location = new Point(ClientSize.Width - 50, 10) };
            close.Click += (s, e) => Close();
            var min = new NeonButton("_", false) { Size = new Size(38, 30), Location = new Point(ClientSize.Width - 94, 10) };
            min.Click += (s, e) => WindowState = FormWindowState.Minimized;
            Controls.Add(close); Controls.Add(min);
        }

        void BuildHome()
        {
            home = new Panel { Location = new Point(0, 48), Size = new Size(560, ClientSize.Height - 48), BackColor = Color.Transparent };
            home.MouseDown += Drag;
            int y = 10;
            if (logo != null)
            {
                var pic = new PictureBox { Image = logo, SizeMode = PictureBoxSizeMode.Zoom, Size = new Size(230, 190), Location = new Point(48, y), BackColor = Color.Transparent };
                home.Controls.Add(pic);
                y += 196;
            }
            else
            {
                home.Controls.Add(new Label { Text = "GTA VI", Font = Theme.Heavy(44), ForeColor = Theme.Text, BackColor = Color.Transparent, AutoSize = true, Location = new Point(44, y) });
                y += 90;
            }
            home.Controls.Add(new Label { Text = "XBOX SERIES VERSION ON PC", Font = Theme.Font(12, FontStyle.Bold), ForeColor = Theme.Orange, BackColor = Color.Transparent, AutoSize = true, Location = new Point(50, y) });
            y += 30;
            hardware = new Label { Text = detected.Summary(), Font = Theme.Font(10, FontStyle.Regular), ForeColor = Theme.Dim, BackColor = Color.Transparent, AutoSize = true, Location = new Point(50, y) };
            home.Controls.Add(hardware);
            y += 40;
            play = new NeonButton("PLAY", true) { Size = new Size(380, 72), Location = new Point(48, y) };
            play.Click += (s, e) => PlayNow();
            home.Controls.Add(play);
            y += 88;
            var buttons = new[] { "SETTINGS", "ADD TO STEAM", "SETUP & UPDATE", "LOGS" };
            for (int i = 0; i < buttons.Length; i++)
            {
                var b = new NeonButton(buttons[i], false) { Size = new Size(184, 46), Location = new Point(48 + (i % 2) * 196, y + (i / 2) * 56) };
                home.Controls.Add(b);
                int which = i;
                b.Click += (s, e) => HomeButton(which);
            }
            y += 120;
            status = new Label { Text = "", Font = Theme.Font(10, FontStyle.Regular), ForeColor = Theme.Text, BackColor = Color.Transparent, AutoSize = true, Location = new Point(50, y) };
            home.Controls.Add(status);
            home.Controls.Add(new Label
            {
                Text = "Not affiliated with Rockstar Games or Take-Two. You need your own copy of the game.",
                Font = Theme.Font(8.5f, FontStyle.Regular), ForeColor = Theme.Dim, BackColor = Color.Transparent, AutoSize = true,
                Location = new Point(50, home.Height - 34)
            });
            Controls.Add(home);
        }

        public void OpenSettings() { LoadSettingsPage(); ShowPage(settingsPage); }

        void HomeButton(int which)
        {
            if (which == 0) { LoadSettingsPage(); ShowPage(settingsPage); }
            else if (which == 1) { using (var f = new SteamForm(settings)) f.ShowDialog(this); }
            else if (which == 2)
            {
                var psi = new ProcessStartInfo("powershell.exe", "-NoExit -NoProfile -ExecutionPolicy Bypass -File \"" + Paths.Setup + "\"");
                psi.UseShellExecute = true; psi.WorkingDirectory = Paths.Root;
                Process.Start(psi);
            }
            else
            {
                Directory.CreateDirectory(Paths.Logs);
                Process.Start("explorer.exe", "\"" + Paths.Logs + "\"");
            }
        }

        void PlayNow()
        {
            if (running != null && !running.HasExited) return;
            running = Game.Start(settings, this);
            if (running == null) return;
            play.Enabled = false;
            play.Text = "RUNNING...";
            status.Text = "The game is starting. The first launch after an update takes a few minutes.";
            WindowState = FormWindowState.Minimized;
            var p = running;
            var t = new Thread(() =>
            {
                p.WaitForExit();
                try
                {
                    BeginInvoke(new Action(() =>
                    {
                        play.Enabled = true; play.Text = "PLAY";
                        status.Text = p.ExitCode == 0 ? "" : "The game ended with an error. Open LOGS to see why.";
                        WindowState = FormWindowState.Normal; Activate();
                    }));
                }
                catch (Exception) { }
            });
            t.IsBackground = true;
            t.Start();
        }

        void OnDetected()
        {
            hardware.Text = detected.Summary();
            if (recommendation != null) recommendation.Text = "Recommended for this PC: " + detected.Recommendation();
            if (settingsPage.Visible) LoadSettingsPage();
        }

        void ShowPage(Panel page)
        {
            home.Visible = page == home;
            settingsPage.Visible = page == settingsPage;
            Invalidate();
        }

        // ---- Settings -------------------------------------------------------

        RadioButton modeAuto, modeCustom;
        ComboBox console, upscale, output, card, build;
        CheckBox rayTracing, safe, fps60, kbm, invertY, panel;
        CheckBox[] ports;
        TrackBar brightness;
        NumericUpDown wait, workers, sensitivity;
        TextBox gamePath, extra, gridKey;
        Panel customBox;
        static readonly string[] PortNames = { "CONSTANTS", "DESCRIPTORS", "CBV", "GUARD", "JOURNAL" };
        static readonly string[] PortHelp = {
            "Constants read in place (faster everywhere)", "Descriptor tables patched (AMD; misses views on NVIDIA)",
            "Constant buffers as raw bytes (AMD; no effect on NVIDIA)", "Shared write-guard lock (faster everywhere)", "Split journal locks (faster everywhere)" };

        Label Heading(Control parent, string text, int y)
        {
            var l = new Label { Text = text, Font = Theme.Font(11, FontStyle.Bold), ForeColor = Theme.Orange, BackColor = Color.Transparent, AutoSize = true, Location = new Point(20, y) };
            parent.Controls.Add(l);
            return l;
        }

        Label Caption(Control parent, string text, int x, int y)
        {
            var l = new Label { Text = text, Font = Theme.Font(9.5f, FontStyle.Regular), ForeColor = Theme.Text, BackColor = Color.Transparent, AutoSize = true, Location = new Point(x, y + 3) };
            parent.Controls.Add(l);
            return l;
        }

        ComboBox Combo(Control parent, int x, int y, int w, params string[] items)
        {
            var c = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList, Location = new Point(x, y), Width = w, FlatStyle = FlatStyle.Flat, BackColor = Color.FromArgb(40, 24, 64), ForeColor = Theme.Text, Font = Theme.Font(9.5f, FontStyle.Regular) };
            c.Items.AddRange(items);
            c.SelectedIndex = 0;
            parent.Controls.Add(c);
            return c;
        }

        CheckBox Check(Control parent, string text, int x, int y)
        {
            var c = new CheckBox { Text = text, Location = new Point(x, y), AutoSize = true, ForeColor = Theme.Text, BackColor = Color.Transparent, Font = Theme.Font(9.5f, FontStyle.Regular), FlatStyle = FlatStyle.Flat };
            parent.Controls.Add(c);
            return c;
        }

        NumericUpDown Number(Control parent, int x, int y, int min, int max, int dflt, int dec)
        {
            var n = new NumericUpDown { Location = new Point(x, y), Width = 80, Minimum = min, Maximum = max, Value = dflt, DecimalPlaces = dec, BackColor = Color.FromArgb(40, 24, 64), ForeColor = Theme.Text, BorderStyle = BorderStyle.FixedSingle };
            if (dec > 0) n.Increment = 0.1m;
            parent.Controls.Add(n);
            return n;
        }

        void BuildSettings()
        {
            settingsPage = new Card { Location = new Point(34, 52), Size = new Size(720, ClientSize.Height - 74) };
            settingsPage.Controls.Add(new Label { Text = "SETTINGS", Font = Theme.Heavy(20), ForeColor = Theme.Text, BackColor = Color.Transparent, AutoSize = true, Location = new Point(20, 12) });
            var scroll = new Panel { Location = new Point(2, 58), Size = new Size(716, settingsPage.Height - 124), AutoScroll = true, BackColor = Color.FromArgb(20, 10, 36) };
            settingsPage.Controls.Add(scroll);

            int y = 8;
            Heading(scroll, "GAME", y); y += 30;
            Caption(scroll, "Game executable", 24, y);
            gamePath = new TextBox { Location = new Point(170, y), Width = 400, BackColor = Color.FromArgb(40, 24, 64), ForeColor = Theme.Text, BorderStyle = BorderStyle.FixedSingle };
            scroll.Controls.Add(gamePath);
            var browse = new NeonButton("BROWSE", false) { Location = new Point(580, y - 3), Size = new Size(96, 28), Font = Theme.Font(9, FontStyle.Bold) };
            browse.Click += (s, e) =>
            {
                using (var d = new OpenFileDialog { Filter = "Your game (game_scarlett_master.exe)|game_scarlett_master.exe|Programs|*.exe", Title = "Choose game_scarlett_master.exe in your own copy of the game" })
                    if (d.ShowDialog(this) == DialogResult.OK) gamePath.Text = d.FileName;
            };
            scroll.Controls.Add(browse);
            y += 40;

            Heading(scroll, "MODE", y); y += 30;
            modeAuto = new RadioButton { Text = "Automatic - the best settings for this PC (recommended)", Location = new Point(24, y), AutoSize = true, ForeColor = Theme.Text, BackColor = Color.Transparent, Font = Theme.Font(10, FontStyle.Bold) };
            scroll.Controls.Add(modeAuto); y += 28;
            recommendation = new Label { Text = "", Font = Theme.Font(9, FontStyle.Regular), ForeColor = Theme.Dim, BackColor = Color.Transparent, Location = new Point(44, y), Size = new Size(640, 34) };
            scroll.Controls.Add(recommendation); y += 36;
            modeCustom = new RadioButton { Text = "Custom - choose everything yourself", Location = new Point(24, y), AutoSize = true, ForeColor = Theme.Text, BackColor = Color.Transparent, Font = Theme.Font(10, FontStyle.Bold) };
            scroll.Controls.Add(modeCustom); y += 36;
            modeAuto.CheckedChanged += (s, e) => customBox.Enabled = modeCustom.Checked;

            customBox = new Panel { Location = new Point(0, y), Size = new Size(690, 760), BackColor = Color.Transparent };
            scroll.Controls.Add(customBox);
            int c = 0;
            Heading(customBox, "PICTURE", c); c += 30;
            Caption(customBox, "Console profile", 24, c);
            console = Combo(customBox, 230, c, 300, "Auto", "Series X - sharper, more memory", "Series S - 1080p, faster, less memory"); c += 34;
            Caption(customBox, "Output resolution (Series X)", 24, c);
            output = Combo(customBox, 230, c, 300, "Game's own", "1920x1080 (faster)", "2560x1440"); c += 34;
            Caption(customBox, "FSR upscaling to 4K", 24, c);
            upscale = Combo(customBox, 230, c, 300, "Off", "Quality", "Balanced", "Performance"); c += 34;
            Caption(customBox, "Brightness (indoor light)", 24, c);
            brightness = new TrackBar { Location = new Point(226, c - 4), Width = 310, Minimum = 20, Maximum = 120, TickFrequency = 10, Value = 80, BackColor = Color.FromArgb(20, 10, 36) };
            customBox.Controls.Add(brightness); c += 44;
            rayTracing = Check(customBox, "Ray-traced lighting (better interiors, about a third slower)", 24, c); c += 28;
            fps60 = Check(customBox, "Unlock above 30 fps (menus and videos at 60)", 24, c); c += 38;

            Heading(customBox, "PERFORMANCE", c); c += 30;
            Caption(customBox, "Graphics card", 24, c);
            card = Combo(customBox, 230, c, 300, "Auto"); c += 34;
            ports = new CheckBox[PortNames.Length];
            for (int i = 0; i < PortNames.Length; i++)
            {
                ports[i] = Check(customBox, "Renderer patch: " + PortHelp[i], 24, c);
                c += 26;
            }
            c += 6;
            Caption(customBox, "Wait for new pipelines (ms)", 24, c);
            wait = Number(customBox, 230, c, 0, 2000, 150, 0);
            Caption(customBox, "Pipeline workers", 330, c);
            workers = Number(customBox, 450, c, 1, 32, 4, 0); c += 34;
            Caption(customBox, "Emulator build", 24, c);
            build = Combo(customBox, 230, c, 300, "diag (default, has logs)", "release (faster, build it in Setup)"); c += 34;
            safe = Check(customBox, "Safe mode (older, slower ways: try it when something is wrong)", 24, c); c += 38;

            Heading(customBox, "CONTROLS & OVERLAY", c); c += 30;
            kbm = Check(customBox, "GTA V-style keyboard and mouse (F2 or ~ toggles mouse look)", 24, c); c += 28;
            Caption(customBox, "Mouse sensitivity", 44, c);
            sensitivity = Number(customBox, 230, c, 0, 10, 1, 1);
            invertY = Check(customBox, "Invert Y", 330, c); c += 34;
            panel = Check(customBox, "Performance overlay (fps, memory, card)", 24, c); c += 38;

            Heading(customBox, "ADVANCED", c); c += 30;
            Caption(customBox, "More switches, one VICTORY_NAME=value per line (README lists them)", 24, c); c += 26;
            extra = new TextBox { Location = new Point(24, c), Size = new Size(640, 70), Multiline = true, ScrollBars = ScrollBars.Vertical, BackColor = Color.FromArgb(40, 24, 64), ForeColor = Theme.Text, BorderStyle = BorderStyle.FixedSingle, Font = new Font("Consolas", 9.5f) };
            customBox.Controls.Add(extra); c += 84;
            Heading(customBox, "STEAM ARTWORK", c); c += 30;
            Caption(customBox, "SteamGridDB API key (optional)", 24, c);
            gridKey = new TextBox { Location = new Point(230, c), Width = 300, BackColor = Color.FromArgb(40, 24, 64), ForeColor = Theme.Text, BorderStyle = BorderStyle.FixedSingle, UseSystemPasswordChar = true };
            customBox.Controls.Add(gridKey); c += 40;
            customBox.Height = c;

            var save = new NeonButton("SAVE", true) { Size = new Size(160, 44), Location = new Point(20, settingsPage.Height - 58), Font = Theme.Heavy(13) };
            save.Click += (s, e) => { SaveSettingsPage(); ShowPage(home); status.Text = "Settings saved."; };
            var reset = new NeonButton("RESET TO RECOMMENDED", false) { Size = new Size(230, 44), Location = new Point(196, settingsPage.Height - 58) };
            reset.Click += (s, e) => { modeAuto.Checked = true; FillFromAuto(); };
            var back = new NeonButton("BACK", false) { Size = new Size(120, 44), Location = new Point(442, settingsPage.Height - 58) };
            back.Click += (s, e) => ShowPage(home);
            settingsPage.Controls.Add(save); settingsPage.Controls.Add(reset); settingsPage.Controls.Add(back);
            Controls.Add(settingsPage);
            settingsPage.BringToFront();
        }

        string AutoValue(string key)
        {
            string v;
            return detected.Auto.TryGetValue(key, out v) ? v : "";
        }

        // The controls show what Automatic would use.
        void FillFromAuto()
        {
            var cons = AutoValue("Console");
            console.SelectedIndex = cons == "series-s" ? 2 : cons == "series-x" ? 1 : 0;
            output.SelectedIndex = 0;
            upscale.SelectedIndex = 0;
            brightness.Value = Clamp((int)(Parse(AutoValue("VICTORY_AMBIENT"), 0.8) * 100), 20, 120);
            rayTracing.Checked = false; fps60.Checked = false; safe.Checked = false;
            card.SelectedIndex = 0;
            for (int i = 0; i < PortNames.Length; i++) ports[i].Checked = AutoValue("VICTORY_PORT_" + PortNames[i]) == "1";
            wait.Value = Clamp((int)Parse(AutoValue("VICTORY_PIPELINE_WAIT_MS"), 500), 0, 2000);
            workers.Value = Clamp((int)Parse(AutoValue("VICTORY_PIPELINE_WORKERS"), 4), 1, 32);
            build.SelectedIndex = 0;
            kbm.Checked = false; invertY.Checked = false; sensitivity.Value = 1; panel.Checked = false;
            extra.Text = "";
        }

        static int Clamp(int v, int lo, int hi) { return Math.Max(lo, Math.Min(hi, v)); }

        static double Parse(string s, double dflt)
        {
            double v;
            return double.TryParse(s, System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out v) ? v : dflt;
        }

        static string Num(double v) { return v.ToString("0.##", System.Globalization.CultureInfo.InvariantCulture); }

        void LoadSettingsPage()
        {
            card.Items.Clear();
            card.Items.Add("Auto");
            foreach (var name in detected.Cards) card.Items.Add(name);
            card.SelectedIndex = 0;
            recommendation.Text = "Recommended for this PC: " + detected.Recommendation();
            gamePath.Text = settings.GameExe();
            gridKey.Text = settings["SteamGridDbKey"];
            FillFromAuto();
            bool custom = settings.Custom;
            modeAuto.Checked = !custom; modeCustom.Checked = custom;
            customBox.Enabled = custom;
            if (!custom) return;
            var s = settings;
            console.SelectedIndex = s["Console"] == "series-x" ? 1 : s["Console"] == "series-s" ? 2 : 0;
            output.SelectedIndex = s["VICTORY_OUTPUT"] == "1920x1080" ? 1 : s["VICTORY_OUTPUT"] == "2560x1440" ? 2 : 0;
            var f = s["Fsr4K"];
            upscale.SelectedIndex = f == "quality" ? 1 : f == "balanced" ? 2 : f == "performance" ? 3 : 0;
            if (s["VICTORY_AMBIENT"].Length > 0) brightness.Value = Clamp((int)(Parse(s["VICTORY_AMBIENT"], 0.8) * 100), 20, 120);
            rayTracing.Checked = s["RayTracing"] == "1";
            fps60.Checked = s["VICTORY_FRAME_INTERVAL_MS"].Length > 0;
            safe.Checked = s["Safe"] == "1";
            var adapter = s["VICTORY_D3D12_ADAPTER"];
            card.SelectedIndex = 0;
            for (int i = 1; i < card.Items.Count; i++) if (adapter.Length > 0 && ((string)card.Items[i]) == adapter) card.SelectedIndex = i;
            for (int i = 0; i < PortNames.Length; i++)
            {
                var v = s["VICTORY_PORT_" + PortNames[i]];
                if (v.Length > 0) ports[i].Checked = v == "1";
            }
            if (s["VICTORY_PIPELINE_WAIT_MS"].Length > 0) wait.Value = Clamp((int)Parse(s["VICTORY_PIPELINE_WAIT_MS"], 150), 0, 2000);
            if (s["VICTORY_PIPELINE_WORKERS"].Length > 0) workers.Value = Clamp((int)Parse(s["VICTORY_PIPELINE_WORKERS"], 4), 1, 32);
            build.SelectedIndex = s["Build"] == "release" ? 1 : 0;
            kbm.Checked = s["VICTORY_KBM_GTA"] == "1";
            if (s["VICTORY_MOUSE_SENS"].Length > 0) sensitivity.Value = (decimal)Math.Max(0, Math.Min(10, Parse(s["VICTORY_MOUSE_SENS"], 1)));
            invertY.Checked = s["VICTORY_MOUSE_INVERT_Y"] == "1";
            panel.Checked = s["VICTORY_PANEL"] == "1";
            extra.Text = s["Extra"].Replace(";", Environment.NewLine);
        }

        void SaveSettingsPage()
        {
            var s = new Settings();
            s["GameExe"] = gamePath.Text.Trim();
            s["SteamGridDbKey"] = gridKey.Text.Trim();
            if (modeAuto.Checked)
            {
                s["Mode"] = "auto";
                s["Tuning"] = "auto";
                s["Console"] = "auto";
            }
            else
            {
                s["Mode"] = "custom";
                s["Tuning"] = "auto"; // the PC's settings first; the ones below win over them
                s["Console"] = new[] { "auto", "series-x", "series-s" }[console.SelectedIndex];
                if (output.SelectedIndex > 0) s["VICTORY_OUTPUT"] = output.SelectedIndex == 1 ? "1920x1080" : "2560x1440";
                if (upscale.SelectedIndex > 0) s["Fsr4K"] = new[] { "", "quality", "balanced", "performance" }[upscale.SelectedIndex];
                s["VICTORY_AMBIENT"] = Num(brightness.Value / 100.0);
                if (rayTracing.Checked) s["RayTracing"] = "1";
                if (fps60.Checked) s["VICTORY_FRAME_INTERVAL_MS"] = "16.667";
                if (safe.Checked) s["Safe"] = "1";
                if (card.SelectedIndex > 0) s["VICTORY_D3D12_ADAPTER"] = (string)card.Items[card.SelectedIndex];
                for (int i = 0; i < PortNames.Length; i++) s["VICTORY_PORT_" + PortNames[i]] = ports[i].Checked ? "1" : "0";
                s["VICTORY_PIPELINE_WAIT_MS"] = ((int)wait.Value).ToString();
                s["VICTORY_PIPELINE_WORKERS"] = ((int)workers.Value).ToString();
                if (build.SelectedIndex == 1) s["Build"] = "release";
                if (kbm.Checked)
                {
                    s["VICTORY_KBM_GTA"] = "1";
                    s["VICTORY_MOUSE_SENS"] = Num((double)sensitivity.Value);
                    if (invertY.Checked) s["VICTORY_MOUSE_INVERT_Y"] = "1";
                }
                if (panel.Checked) s["VICTORY_PANEL"] = "1";
                var lines = extra.Text.Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries);
                var kept = new List<string>();
                foreach (var line in lines)
                {
                    var t = line.Trim();
                    int eq = t.IndexOf('=');
                    if (eq > 0 && t.StartsWith("VICTORY_", StringComparison.OrdinalIgnoreCase))
                    {
                        s[t.Substring(0, eq).Trim().ToUpperInvariant()] = t.Substring(eq + 1).Trim();
                        kept.Add(t);
                    }
                }
                if (kept.Count > 0) s["Extra"] = string.Join(";", kept.ToArray());
            }
            settings = s;
            settings.Save();
        }
    }

    // ---- Steam --------------------------------------------------------------

    class SteamForm : Form
    {
        readonly Settings settings;
        RadioButton launcher, direct, local, online;
        Label log;

        public SteamForm(Settings s)
        {
            settings = s;
            Text = "Add to Steam";
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false; MinimizeBox = false;
            StartPosition = FormStartPosition.CenterParent;
            ClientSize = new Size(560, 380);
            BackColor = Theme.Night;
            ForeColor = Theme.Text;
            Font = Theme.Font(10, FontStyle.Regular);
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); } catch (Exception) { }
            Controls.Add(new Label { Text = "ADD TO STEAM", Font = Theme.Heavy(16), ForeColor = Theme.Pink, AutoSize = true, Location = new Point(20, 14) });
            Controls.Add(new Label { Text = "What should the Steam library entry start?", AutoSize = true, Location = new Point(22, 60) });
            launcher = new RadioButton { Text = "This launcher (settings menu first)", Checked = true, AutoSize = true, Location = new Point(34, 86) };
            direct = new RadioButton { Text = "The game directly (Play GTA VI.exe, saved settings)", AutoSize = true, Location = new Point(34, 112) };
            Controls.Add(launcher); Controls.Add(direct);
            Controls.Add(new Label { Text = "Library artwork (cover, banner, background, icon):", AutoSize = true, Location = new Point(22, 150) });
            var p2 = new Panel { Location = new Point(30, 172), Size = new Size(520, 60) };
            local = new RadioButton { Text = "Made from your own game files", Checked = true, AutoSize = true, Location = new Point(4, 4) };
            online = new RadioButton { Text = "Download from SteamGridDB (API key in Settings > Steam artwork)", AutoSize = true, Location = new Point(4, 30) };
            p2.Controls.Add(local); p2.Controls.Add(online);
            Controls.Add(p2);
            online.Enabled = settings["SteamGridDbKey"].Length > 0;
            log = new Label { Text = "Steam has to be closed while the entry is added; it is restarted after.", Location = new Point(22, 244), Size = new Size(516, 70), ForeColor = Theme.Dim };
            Controls.Add(log);
            var add = new NeonButton("ADD", true) { Size = new Size(160, 44), Location = new Point(20, 320), Font = Theme.Heavy(13) };
            add.Click += (s2, e) => Add();
            var cancel = new NeonButton("CLOSE", false) { Size = new Size(120, 44), Location = new Point(196, 320) };
            cancel.Click += (s2, e) => Close();
            Controls.Add(add); Controls.Add(cancel);
        }

        void Say(string text) { log.Text = text; log.Refresh(); }

        void Add()
        {
            try
            {
                string exe = direct.Checked ? Paths.DirectExe : Paths.LauncherExe;
                if (!File.Exists(exe)) { Say("Not found: " + exe + ". Run Setup to build it."); return; }
                string name = direct.Checked ? "Grand Theft Auto VI" : "Grand Theft Auto VI (X2Win Launcher)";
                string steam = SteamShortcuts.SteamDir();
                if (steam == null) { Say("Steam is not installed (no Steam folder found)."); return; }
                bool wasRunning = Process.GetProcessesByName("steam").Length > 0;
                if (wasRunning)
                {
                    if (MessageBox.Show(this, "Steam has to close while the game is added. Close Steam now?", "Add to Steam", MessageBoxButtons.OKCancel, MessageBoxIcon.Question) != DialogResult.OK) return;
                    Say("Closing Steam...");
                    SteamShortcuts.CloseSteam(steam);
                }
                var users = SteamShortcuts.Users(steam);
                if (users.Count == 0) { Say("No Steam account found on this PC: sign in to Steam once first."); return; }
                uint appid = 0;
                foreach (var user in users) appid = SteamShortcuts.AddShortcut(user, name, exe, Paths.ArtFile("icon.ico"));
                Say("Added for " + users.Count + " Steam account(s). Putting in the artwork...");
                int pictures = 0;
                foreach (var user in users)
                {
                    var grid = Path.Combine(user, "config", "grid");
                    Directory.CreateDirectory(grid);
                    pictures = online.Checked ? SteamArt.FromSteamGridDb(settings["SteamGridDbKey"], grid, appid, Say) : 0;
                    if (pictures == 0) pictures = SteamArt.FromLocal(grid, appid);
                }
                Say("Done: \"" + name + "\" is in your Steam library with " + pictures + " pictures." + (wasRunning ? " Starting Steam again..." : ""));
                if (wasRunning) Process.Start(Path.Combine(steam, "steam.exe"));
            }
            catch (Exception ex)
            {
                Say("Could not add it: " + ex.Message);
            }
        }
    }

    static class SteamArt
    {
        // From the pictures scripts\build-launcher.ps1 made of the player's own files.
        public static int FromLocal(string grid, uint appid)
        {
            int n = 0;
            n += Copy("steam_portrait.png", Path.Combine(grid, appid + "p.png"));
            n += Copy("steam_wide.png", Path.Combine(grid, appid + ".png"));
            n += Copy("steam_hero.png", Path.Combine(grid, appid + "_hero.png"));
            n += Copy("steam_logo.png", Path.Combine(grid, appid + "_logo.png"));
            return n;
        }

        static int Copy(string name, string to)
        {
            var from = Paths.ArtFile(name);
            if (!File.Exists(from)) return 0;
            File.Copy(from, to, true);
            return 1;
        }

        // SteamGridDB (www.steamgriddb.com): community artwork, with the player's own API key.
        public static int FromSteamGridDb(string key, string grid, uint appid, Action<string> say)
        {
            if (key.Length == 0) return 0;
            ServicePointManager.SecurityProtocol = (SecurityProtocolType)3072; // TLS 1.2
            var json = new System.Web.Script.Serialization.JavaScriptSerializer();
            using (var web = new WebClient())
            {
                web.Headers[HttpRequestHeader.Authorization] = "Bearer " + key;
                web.Headers[HttpRequestHeader.UserAgent] = "X2Win-Launcher";
                say("Looking up the game on SteamGridDB...");
                var found = json.Deserialize<Dictionary<string, object>>(web.DownloadString("https://www.steamgriddb.com/api/v2/search/autocomplete/" + Uri.EscapeDataString("Grand Theft Auto VI")));
                var games = found["data"] as System.Collections.ArrayList;
                if (games == null || games.Count == 0) return 0;
                var id = ((Dictionary<string, object>)games[0])["id"].ToString();
                int n = 0;
                var kinds = new[] {
                    new[] { "grids", "?dimensions=600x900", appid + "p" },
                    new[] { "grids", "?dimensions=920x430,460x215", appid.ToString() },
                    new[] { "heroes", "", appid + "_hero" },
                    new[] { "logos", "", appid + "_logo" },
                };
                foreach (var k in kinds)
                {
                    try
                    {
                        web.Headers[HttpRequestHeader.Authorization] = "Bearer " + key;
                        var list = json.Deserialize<Dictionary<string, object>>(web.DownloadString("https://www.steamgriddb.com/api/v2/" + k[0] + "/game/" + id + k[1]));
                        var data = list["data"] as System.Collections.ArrayList;
                        if (data == null || data.Count == 0) continue;
                        var url = ((Dictionary<string, object>)data[0])["url"].ToString();
                        var ext = Path.GetExtension(new Uri(url).AbsolutePath);
                        if (ext.Length == 0) ext = ".png";
                        say("Downloading " + k[0] + "...");
                        web.Headers.Remove(HttpRequestHeader.Authorization);
                        web.DownloadFile(url, Path.Combine(grid, k[2] + ext));
                        n++;
                    }
                    catch (Exception) { }
                }
                return n;
            }
        }
    }

    // Steam's shortcuts.vdf (binary key-values) for non-Steam games.
    static class SteamShortcuts
    {
        public static string SteamDir()
        {
            var path = Registry.GetValue(@"HKEY_CURRENT_USER\Software\Valve\Steam", "SteamPath", null) as string;
            if (path != null) path = path.Replace('/', '\\');
            if (path == null || !Directory.Exists(path)) path = @"C:\Program Files (x86)\Steam";
            return Directory.Exists(path) ? path : null;
        }

        public static void CloseSteam(string steam)
        {
            try { Process.Start(Path.Combine(steam, "steam.exe"), "-shutdown"); } catch (Exception) { }
            for (int i = 0; i < 60 && Process.GetProcessesByName("steam").Length > 0; i++) Thread.Sleep(500);
            foreach (var p in Process.GetProcessesByName("steam")) { try { p.Kill(); } catch (Exception) { } }
            Thread.Sleep(1000);
        }

        public static List<string> Users(string steam)
        {
            var list = new List<string>();
            var root = Path.Combine(steam, "userdata");
            if (!Directory.Exists(root)) return list;
            foreach (var dir in Directory.GetDirectories(root))
            {
                var name = Path.GetFileName(dir);
                if (name != "0" && name != "anonymous" && name.All(char.IsDigit)) list.Add(dir);
            }
            return list;
        }

        // Steam's id for a shortcut: CRC-32 of the quoted exe and the name, top bit set.
        public static uint AppId(string exeQuoted, string name)
        {
            uint crc = 0xFFFFFFFF;
            foreach (var b in Encoding.UTF8.GetBytes(exeQuoted + name))
            {
                crc ^= b;
                for (int k = 0; k < 8; k++) crc = (crc & 1) != 0 ? (crc >> 1) ^ 0xEDB88320u : crc >> 1;
            }
            return (~crc) | 0x80000000u;
        }

        class Node
        {
            public byte Type; public string Key; public string Str; public uint Int; public ulong Long;
            public List<Node> Children = new List<Node>();
            public Node Find(string key)
            {
                foreach (var c in Children) if (string.Equals(c.Key, key, StringComparison.OrdinalIgnoreCase)) return c;
                return null;
            }
        }

        static string ReadString(BinaryReader r)
        {
            var bytes = new List<byte>();
            byte b;
            while ((b = r.ReadByte()) != 0) bytes.Add(b);
            return Encoding.UTF8.GetString(bytes.ToArray());
        }

        static List<Node> ReadMap(BinaryReader r)
        {
            var list = new List<Node>();
            while (true)
            {
                byte type = r.ReadByte();
                if (type == 8) return list;
                var n = new Node { Type = type, Key = ReadString(r) };
                if (type == 0) n.Children = ReadMap(r);
                else if (type == 1) n.Str = ReadString(r);
                else if (type == 2) n.Int = r.ReadUInt32();
                else if (type == 7) n.Long = r.ReadUInt64();
                else throw new InvalidDataException("shortcuts.vdf: unknown type " + type);
                list.Add(n);
            }
        }

        static void WriteString(BinaryWriter w, string s) { w.Write(Encoding.UTF8.GetBytes(s ?? "")); w.Write((byte)0); }

        static void WriteMap(BinaryWriter w, List<Node> list)
        {
            foreach (var n in list)
            {
                w.Write(n.Type);
                WriteString(w, n.Key);
                if (n.Type == 0) WriteMap(w, n.Children);
                else if (n.Type == 1) WriteString(w, n.Str);
                else if (n.Type == 2) w.Write(n.Int);
                else if (n.Type == 7) w.Write(n.Long);
            }
            w.Write((byte)8);
        }

        static Node S(string k, string v) { return new Node { Type = 1, Key = k, Str = v }; }
        static Node I(string k, uint v) { return new Node { Type = 2, Key = k, Int = v }; }

        // Adds (or updates) the shortcut for one Steam account; returns its app id.
        public static uint AddShortcut(string userDir, string name, string exe, string icon)
        {
            var config = Path.Combine(userDir, "config");
            Directory.CreateDirectory(config);
            var file = Path.Combine(config, "shortcuts.vdf");
            var top = new List<Node>();
            Node shortcuts = null;
            if (File.Exists(file) && new FileInfo(file).Length > 0)
            {
                File.Copy(file, file + ".x2win-backup", true);
                using (var r = new BinaryReader(File.OpenRead(file))) top = ReadMap(r);
                shortcuts = top.FirstOrDefault(n => string.Equals(n.Key, "shortcuts", StringComparison.OrdinalIgnoreCase));
            }
            if (shortcuts == null) { shortcuts = new Node { Type = 0, Key = "shortcuts" }; top.Add(shortcuts); }
            var quoted = "\"" + exe + "\"";
            uint appid = AppId(quoted, name);
            // The same program added before: replaced, not doubled.
            shortcuts.Children.RemoveAll(e =>
            {
                var x = e.Find("Exe") ?? e.Find("exe");
                return x != null && string.Equals((x.Str ?? "").Trim('"'), exe, StringComparison.OrdinalIgnoreCase);
            });
            var entry = new Node { Type = 0, Key = "" };
            entry.Children.Add(I("appid", appid));
            entry.Children.Add(S("AppName", name));
            entry.Children.Add(S("Exe", quoted));
            entry.Children.Add(S("StartDir", "\"" + Path.GetDirectoryName(exe) + "\\\""));
            entry.Children.Add(S("icon", File.Exists(icon) ? icon : exe));
            entry.Children.Add(S("ShortcutPath", ""));
            entry.Children.Add(S("LaunchOptions", ""));
            entry.Children.Add(I("IsHidden", 0));
            entry.Children.Add(I("AllowDesktopConfig", 1));
            entry.Children.Add(I("AllowOverlay", 1));
            entry.Children.Add(I("OpenVR", 0));
            entry.Children.Add(I("Devkit", 0));
            entry.Children.Add(S("DevkitGameID", ""));
            entry.Children.Add(I("DevkitOverrideAppID", 0));
            entry.Children.Add(I("LastPlayTime", 0));
            entry.Children.Add(S("FlatpakAppID", ""));
            entry.Children.Add(new Node { Type = 0, Key = "tags" });
            shortcuts.Children.Add(entry);
            for (int i = 0; i < shortcuts.Children.Count; i++) shortcuts.Children[i].Key = i.ToString();
            using (var w = new BinaryWriter(File.Create(file))) WriteMap(w, top);
            return appid;
        }
    }
}
