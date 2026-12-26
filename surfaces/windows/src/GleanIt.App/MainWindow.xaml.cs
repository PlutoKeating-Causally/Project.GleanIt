namespace GleanIt.App;

using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.Win32;
using Windows.UI;
using Windows.UI.ViewManagement;

/// <summary>最小窗口：说明管理页在哪里、打开它，并管送出去之前抹什么。</summary>
public sealed partial class MainWindow : Window
{
    // Unpackaged WinUI shell: HKCU does not require package identity or elevation.
    private const string PreferenceKey = @"HKEY_CURRENT_USER\Software\GleanIt\Appearance";
    private const string DarkTheme = "dark";
    private const string LightTheme = "light";

    public MainWindow()
    {
        InitializeComponent();
        Title = "GleanIt";
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "gleanit.ico"));
        var scale = GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)) / 96.0;
        AppWindow.Resize(new((int)(560 * scale), (int)(760 * scale)));
        var saved = ReadTheme();
        ThemeToggle.IsChecked = saved is LightTheme or "morning";
        ApplyTheme();
        if (saved == "morning") SaveTheme(LightTheme);
        Activated += (_, e) =>
        {
            if (e.WindowActivationState == WindowActivationState.Deactivated) return;
            Products.Refresh();
            Sending.Refresh();
        };
    }

    private void ApplyTheme()
    {
        var light = ThemeToggle.IsChecked == true;
        Shell.RequestedTheme = light ? ElementTheme.Light : ElementTheme.Dark;
        SunGlyph.Visibility = light ? Visibility.Collapsed : Visibility.Visible;
        MoonGlyph.Visibility = light ? Visibility.Visible : Visibility.Collapsed;
        PaintTitleBar(light);
    }

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(nint window);

    /// <summary>标题栏与窗口同色；高对比度时留给系统。Windows 10 上不支持，保持原样。</summary>
    private void PaintTitleBar(bool light)
    {
        if (!AppWindowTitleBar.IsCustomizationSupported() || new AccessibilitySettings().HighContrast) return;
        var canvas = light ? Color.FromArgb(255, 0xF6, 0xF5, 0xF1) : Color.FromArgb(255, 0x16, 0x18, 0x27);
        var ink = light ? Color.FromArgb(255, 0x1B, 0x1A, 0x17) : Color.FromArgb(255, 0xE9, 0xE7, 0xF2);
        var bar = AppWindow.TitleBar;
        bar.BackgroundColor = bar.InactiveBackgroundColor = canvas;
        bar.ButtonBackgroundColor = bar.ButtonInactiveBackgroundColor = canvas;
        bar.ForegroundColor = bar.InactiveForegroundColor = ink;
        bar.ButtonForegroundColor = bar.ButtonInactiveForegroundColor = ink;
    }

    private static bool IsPreferenceUnavailable(Exception error) =>
        error is IOException or UnauthorizedAccessException or System.Security.SecurityException;

    private string? ReadTheme()
    {
        try
        {
            return Registry.GetValue(PreferenceKey, "Theme", null) as string;
        }
        catch (Exception error) when (IsPreferenceUnavailable(error))
        {
            StatusText.Text = "无法读取外观偏好，本次使用深色。";
            return null;
        }
    }

    private void SaveTheme(string theme)
    {
        try
        {
            Registry.SetValue(PreferenceKey, "Theme", theme);
        }
        catch (Exception error) when (IsPreferenceUnavailable(error))
        {
            StatusText.Text = "外观已切换，但无法在重启后保留。";
        }
    }

    private void OnThemeClick(object sender, RoutedEventArgs e)
    {
        ApplyTheme();
        SaveTheme(ThemeToggle.IsChecked == true ? LightTheme : DarkTheme);
    }

    private void OnOpenGovernance(object sender, RoutedEventArgs e)
    {
        _ = sender;
        _ = e;
        StatusText.Text = TryRunGlitOpen()
            ? "已经在浏览器里打开。"
            : "没有找到 glit，重新安装 GleanIt 再试。";
    }

    /// <summary>安装包把窗口放在 window\，命令行放在旁边的 bin\；从源码运行时用 PATH 里的。</summary>
    private static string Glit
    {
        get
        {
            var installed = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "..", "bin", "glit.exe"));
            return File.Exists(installed) ? installed : "glit";
        }
    }

    private static bool TryRunGlitOpen()
    {
        try
        {
            var start = new ProcessStartInfo(Glit, "open")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
            };
            using var process = Process.Start(start);
            return process is not null;
        }
        catch (Win32Exception)
        {
            return false;
        }
        catch (InvalidOperationException)
        {
            return false;
        }
    }
}
