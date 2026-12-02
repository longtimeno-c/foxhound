// The Foxhound mark: a flat fox head (orange fur, a light lower face, dark eyes and nose) on a dark rounded
// square, in the launcher's theme colours. It is drawn here from a handful of polygons, so the repository holds
// no image: scripts\build-launcher.ps1 compiles this file alone with MAKE_ICON defined, runs it to write
// target\launcher\foxhound.ico, and gives that to the compiler as Foxhound.exe's icon (/win32icon). The launcher
// draws the same icon for its windows (Mark.Icon).
//
// apps\victory\build.rs draws the same shapes with the same sampling for victory.exe; change both together.
//
// Each pixel is the average of a grid of samples; each sample takes the colour of the last shape that holds it
// (even-odd rule), or none (transparent) outside the square.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;

namespace Foxhound
{
    static class Mark
    {
        // The sizes Windows asks for: title bar and small icons (16, 24), the taskbar and Alt+Tab (32, 48),
        // Explorer's views (64, 256).
        public static readonly int[] Sizes = { 16, 24, 32, 48, 64, 256 };

        class Shape
        {
            public Color Fill;
            public float[] Points;   // x, y pairs in a unit square, y downwards
            public Shape(Color fill, params float[] points) { Fill = fill; Points = points; }
        }

        static readonly Color Back = Color.FromArgb(24, 26, 31);      // Theme.Back
        static readonly Color Fur = Color.FromArgb(232, 142, 48);     // Theme.Accent
        static readonly Color Face = Color.FromArgb(244, 236, 224);
        static readonly Color Dark = Color.FromArgb(24, 26, 31);

        static Shape[] shapes;

        static Shape[] Shapes()
        {
            if (shapes != null) return shapes;
            List<Shape> all = new List<Shape>();
            all.Add(new Shape(Back, RoundedSquare(0.22f, 8)));
            all.Add(new Shape(Fur, 0.14f, 0.10f, 0.40f, 0.32f, 0.60f, 0.32f, 0.86f, 0.10f, 0.88f, 0.54f, 0.50f, 0.90f, 0.12f, 0.54f));
            all.Add(new Shape(Dark, 0.20f, 0.21f, 0.34f, 0.33f, 0.21f, 0.40f));
            all.Add(new Shape(Dark, 0.80f, 0.21f, 0.66f, 0.33f, 0.79f, 0.40f));
            all.Add(new Shape(Face, 0.12f, 0.54f, 0.40f, 0.60f, 0.50f, 0.70f, 0.60f, 0.60f, 0.88f, 0.54f, 0.50f, 0.90f));
            all.Add(new Shape(Dark, 0.27f, 0.43f, 0.43f, 0.48f, 0.41f, 0.54f, 0.29f, 0.50f));
            all.Add(new Shape(Dark, 0.73f, 0.43f, 0.57f, 0.48f, 0.59f, 0.54f, 0.71f, 0.50f));
            all.Add(new Shape(Dark, 0.42f, 0.79f, 0.58f, 0.79f, 0.50f, 0.90f));
            shapes = all.ToArray();
            return shapes;
        }

        // The unit square with corners of the given radius, each corner as `steps` straight pieces.
        static float[] RoundedSquare(float r, int steps)
        {
            float[] centres = { 1 - r, r, r, r, r, 1 - r, 1 - r, 1 - r };   // top right, top left, bottom left, bottom right
            List<float> p = new List<float>();
            for (int c = 0; c < 4; c++)
                for (int s = 0; s <= steps; s++)
                {
                    double a = (c * 90 + s * 90.0 / steps) * Math.PI / 180;
                    p.Add(centres[2 * c] + (float)(r * Math.Cos(a)));
                    p.Add(centres[2 * c + 1] - (float)(r * Math.Sin(a)));
                }
            return p.ToArray();
        }

        static bool Inside(float[] p, float x, float y)
        {
            bool inside = false;
            int n = p.Length / 2;
            for (int i = 0, j = n - 1; i < n; j = i++)
            {
                float xi = p[2 * i], yi = p[2 * i + 1], xj = p[2 * j], yj = p[2 * j + 1];
                if ((yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi) inside = !inside;
            }
            return inside;
        }

        // The icon at one size: rows top-down, 4 bytes a pixel in the order blue, green, red, alpha.
        public static byte[] Pixels(int size)
        {
            Shape[] all = Shapes();
            int grid = size >= 64 ? 4 : 8;
            byte[] px = new byte[size * size * 4];
            for (int y = 0; y < size; y++)
                for (int x = 0; x < size; x++)
                {
                    int r = 0, g = 0, b = 0, covered = 0;
                    for (int sy = 0; sy < grid; sy++)
                        for (int sx = 0; sx < grid; sx++)
                        {
                            float ux = (x + (sx + 0.5f) / grid) / size, uy = (y + (sy + 0.5f) / grid) / size;
                            Shape hit = null;
                            foreach (Shape s in all) if (Inside(s.Points, ux, uy)) hit = s;
                            if (hit == null) continue;
                            r += hit.Fill.R; g += hit.Fill.G; b += hit.Fill.B; covered++;
                        }
                    int at = (y * size + x) * 4;
                    if (covered == 0) continue;
                    px[at] = (byte)((b + covered / 2) / covered);
                    px[at + 1] = (byte)((g + covered / 2) / covered);
                    px[at + 2] = (byte)((r + covered / 2) / covered);
                    px[at + 3] = (byte)((covered * 255 + grid * grid / 2) / (grid * grid));
                }
            return px;
        }

        // A .ico with every size, each as a 32-bit bitmap (with an all-clear AND mask), which every Windows
        // version and System.Drawing.Icon read.
        public static byte[] Ico()
        {
            List<byte[]> images = new List<byte[]>();
            foreach (int size in Sizes) images.Add(Dib(size));
            MemoryStream m = new MemoryStream();
            BinaryWriter w = new BinaryWriter(m);
            w.Write((ushort)0); w.Write((ushort)1); w.Write((ushort)Sizes.Length);
            int offset = 6 + 16 * Sizes.Length;
            for (int i = 0; i < Sizes.Length; i++)
            {
                w.Write((byte)(Sizes[i] & 0xFF)); w.Write((byte)(Sizes[i] & 0xFF));   // (256 is written as 0)
                w.Write((byte)0); w.Write((byte)0);
                w.Write((ushort)1); w.Write((ushort)32);
                w.Write(images[i].Length); w.Write(offset);
                offset += images[i].Length;
            }
            foreach (byte[] image in images) w.Write(image);
            w.Flush();
            return m.ToArray();
        }

        static byte[] Dib(int size)
        {
            byte[] px = Pixels(size);
            int maskRow = (size + 31) / 32 * 4;
            MemoryStream m = new MemoryStream();
            BinaryWriter w = new BinaryWriter(m);
            w.Write(40); w.Write(size); w.Write(size * 2);   // BITMAPINFOHEADER; the height counts the mask too
            w.Write((ushort)1); w.Write((ushort)32);
            w.Write(0); w.Write(size * size * 4 + maskRow * size);
            w.Write(0); w.Write(0); w.Write(0); w.Write(0);
            for (int y = size - 1; y >= 0; y--) w.Write(px, y * size * 4, size * 4);   // rows bottom-up
            w.Write(new byte[maskRow * size]);
            w.Flush();
            return m.ToArray();
        }

        static Icon icon;

        // The icon for the launcher's windows (all sizes, so Windows picks the title bar's and the taskbar's).
        public static Icon Icon
        {
            get
            {
                if (icon == null) icon = new Icon(new MemoryStream(Ico()));
                return icon;
            }
        }

#if MAKE_ICON
        // make-icon <out.ico> [<preview.png> <size>]
        static int Main(string[] args)
        {
            if (args.Length < 1) { Console.Error.WriteLine("usage: make-icon <out.ico> [<preview.png> <size>]"); return 2; }
            File.WriteAllBytes(args[0], Ico());
            if (args.Length >= 3)
            {
                int size = int.Parse(args[2]);
                byte[] px = Pixels(size);
                using (Bitmap bmp = new Bitmap(size, size, System.Drawing.Imaging.PixelFormat.Format32bppArgb))
                {
                    System.Drawing.Imaging.BitmapData data = bmp.LockBits(new Rectangle(0, 0, size, size),
                        System.Drawing.Imaging.ImageLockMode.WriteOnly, bmp.PixelFormat);
                    for (int y = 0; y < size; y++)
                        System.Runtime.InteropServices.Marshal.Copy(px, y * size * 4, data.Scan0 + y * data.Stride, size * 4);
                    bmp.UnlockBits(data);
                    bmp.Save(args[1], System.Drawing.Imaging.ImageFormat.Png);
                }
            }
            return 0;
        }
#endif
    }
}
