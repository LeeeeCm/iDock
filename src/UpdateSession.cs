using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text.Json;
using System.Windows;

namespace IDock;

internal sealed class UpdateSession : IDisposable
{
    private readonly CancellationTokenSource lifetime=new();
    private UpdatePackage? next;
    internal event Action? Changed;
    internal string Status { get; private set; } = $"iDock {UpdatePackage.Current}";
    internal bool Busy { get; private set; }
    internal string ActionLabel => next==null ? "检查更新" : "下载并安装";

    internal async Task Run(DesktopHost host)
    {
        if (Busy || lifetime.IsCancellationRequested || host.Preview) return;
        using var timeout=CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        timeout.CancelAfter(TimeSpan.FromMinutes(15));
        var token=timeout.Token;
        Busy=true;
        Status=next==null ? "正在检查更新…" : "正在下载并验证…";
        Changed?.Invoke();
        string? temp=null;
        try
        {
            if (next==null)
            {
                var package=await UpdatePackage.CheckAsync(token);
                if (package.Version>UpdatePackage.Current) next=package;
                Status=next==null ? $"已是最新版本 · {UpdatePackage.Current}" : $"{next.Version} 可用 · 安装时将退出 iDock";
                return;
            }

            var folder=Directory.CreateDirectory(Path.Combine(Environment.GetFolderPath(
                Environment.SpecialFolder.LocalApplicationData),"iDock","Updates")).FullName;
            temp=Path.Combine(folder,Guid.NewGuid().ToString("N")+".part");
            await next.DownloadAsync(temp,token);
            using (var staged=new FileStream(temp,FileMode.Open,FileAccess.Read,FileShare.Read,65536,true))
                await next.VerifyFileAsync(staged,token);
            var path=Path.Combine(folder,"iDock-Setup.exe");
            // Keep Windows download-origin checks in place, including SmartScreen.
            await File.WriteAllTextAsync(temp+":Zone.Identifier","[ZoneTransfer]\r\nZoneId=3\r\n",token);
            File.Move(temp,path,true);
            using var file=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read,65536,true);
            await next.VerifyFileAsync(file,token);
            token.ThrowIfCancellationRequested();
            using var installer=Process.Start(new ProcessStartInfo(path) { UseShellExecute=true });
            if (installer==null) throw new InvalidOperationException();
            host.Exit();
        }
        catch(Exception ex) when (ex is InvalidDataException or CryptographicException or JsonException or
            FormatException or KeyNotFoundException or OverflowException)
        {
            Status="更新验证失败，已停止";
            next=null;
        }
        catch(Exception ex) when (ex is IOException or UnauthorizedAccessException or HttpRequestException or
            OperationCanceledException or Win32Exception or InvalidOperationException)
        {
            Status="未能完成更新，请重试";
            next=null;
        }
        finally
        {
            if (temp!=null)
            {
                try { File.Delete(temp); }
                catch(Exception e) when (e is IOException or UnauthorizedAccessException) { }
            }
            Busy=false;
            if(!lifetime.IsCancellationRequested) Changed?.Invoke();
        }
    }

    public void Dispose()
    {
        lifetime.Cancel();
        lifetime.Dispose();
    }
}

public partial class DockWindow
{
    private void RefreshUpdates()
    {
        CheckUpdates.IsEnabled=host is { Preview:false, Updates.Busy:false };
        UpdateStatus.Text=host is { Preview:false } ? host.Updates.Status : "预览模式不检查更新";
        CheckUpdates.Content=host?.Updates.ActionLabel ?? "检查更新";
    }

    private async void UpdateClick(object sender,RoutedEventArgs e)
    {
        if (host!=null) await host.Updates.Run(host);
    }
}
