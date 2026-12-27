using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using IDock;
using IDock.Controls;

internal static class DockOfflineChecks
{
    // No Show, process launches, Shell changes, foreground input or user files.
    internal static void Run()
    {
        int checks=0;
        void Check(bool ok,string label)
        {
            if (!ok) throw new Exception(label);
            checks++;
        }
        var bounds=new PixelRect(-1920,-80,0,1000);
        var display=new Display(1,bounds,bounds,false,1.25);
        var (top,claim)=MenuReservations.Plan(display,null,true);
        var work=bounds with {Top=top};
        Check(top==-41 && claim!=null,"DPI reservation");
        Check(MenuReservations.Plan(display with {Work=work},claim,true)==(top,claim),"stable inset");
        Check(MenuReservations.Plan(display with {Work=work},claim,false)==(bounds.Top,null),"release");
        Check(!NativeWindows.FrameCurrent(display,bounds,work),"stale DWM geometry");
        Check(MenuReservations.Plan(display with {Work=work with {Top=3}},claim,false)==(3,null),"foreign inset");
        Check(RegisteredApps.Valid("Microsoft.Paint_8wekyb3d8bbwe!App"),"registered app");
        Check(!RegisteredApps.Valid("Microsoft.Paint_8wekyb3d8bbwe!App /arg"),"no commands");
        var root=Directory.CreateTempSubdirectory("idock-offline-");
        try
        {
            var path=Path.Combine(root.FullName,"一份 文档.txt");
            File.WriteAllText(path,"fixture");
            File.SetLastWriteTimeUtc(path,DateTime.UtcNow.AddHours(-1));
            root.CreateSubdirectory("Folder");
            var files=BarPanel.ReadFolder(root.FullName,CancellationToken.None);
            Check(files.Length==2 && files[0].Folder && files[1].Name=="一份 文档.txt","folder ordering");
            using var cancelled=new CancellationTokenSource();
            cancelled.Cancel();
            try { BarPanel.ReadFolder(root.FullName,cancelled.Token); throw new Exception("cancellation lost"); }
            catch(OperationCanceledException){checks++;}
            Check(DocumentActions.IsDocument(path) && !DocumentActions.IsDocument(@"\\server\test.pdf"),"local document");
            Check(!DocumentActions.IsDocument(@"C:\file.lnk") && !DocumentActions.IsDocument(@"C:\a.exe"),"keep pin drops");
            Check(!DocumentActions.AcceptsFiles(new(@"C:\cmd.exe")) && !DocumentActions.AcceptsFiles(new(@"C:\app.exe","--other")),"no command targets");
            Check(DockWindow.OverDocumentTarget(20,40) && !DockWindow.OverDocumentTarget(3,40),"drop zones");
            var classified=DockDropClassifier.Classify([path,files[0].Path],1);
            Check(classified.PinPaths.Count==1 && classified.StackFolderPaths.Count==1,"pin and folder fallback");
        }
        finally
        {
            File.Delete(Path.Combine(root.FullName,"一份 文档.txt"));
            if (Directory.Exists(Path.Combine(root.FullName,"Folder"))) Directory.Delete(Path.Combine(root.FullName,"Folder"));
            root.Delete();
        }
        var notice=new IDock.Activity().Add("(12) Inbox").Add("下载 42.5%").Add("12 条未读");
        Check(notice.Unread==12 && notice.Percent==42,"dedup counts and progress");
        Check(new IDock.Activity().Add("Zoom 50%").Add("下载 100%")==default,"no zoom or completed progress");
        Check(new IDock.Activity().Add("【108】聊天").Unread==108,"badge");
        Check(new IDock.Activity().Add("复制 0%").Percent==0,"zero progress");
        foreach(var edge in Enum.GetValues<DockEdge>())
        {
            var (x,y)=edge.Direction();
            Check(DockWindow.GripSize(48,edge,new Vector(-15*x,-15*y),1.5)==58,"drag DPI "+edge);
            Check(DockWindow.GripSize(48,edge,new Vector(120*x,120*y),1)==24,"lower bound");
            Check(DockWindow.GripSize(48,edge,new Vector(-120*x,-120*y),1)==96,"upper bound");
        }
        for (int i=0;i<20;i++)
        {
            var a=DockWindow.FlightPose(i*.05,true);
            var b=DockWindow.FlightPose((i+1)*.05,true);
            var c=DockWindow.FlightPose(i*.05,false);
            var d=DockWindow.FlightPose((i+1)*.05,false);
            Check(a.Scale<b.Scale && c.Scale>d.Scale && a.Opacity is >=0 and <=1,"smooth motion");
        }
        var local=new WindowRef(10,20,30,"local",1);
        Check(NativeWindows.Preferred([local with {Monitor=2,Handle=11},local],1,11)==local,"local first");
        var dock=new DockWindow(true,true);
        Check(dock.SizeGrip.Focusable==false && dock.Divider.Width==2,"divider XAML");
        var activity=new DockActivity { Width=64,Height=64 };
        activity.Show(notice);
        var layer=new Grid {Width=64,Height=64};
        layer.Children.Add(activity);
        layer.Measure(new Size(64,64));
        layer.Arrange(new Rect(0,0,64,64));
        var art=new RenderTargetBitmap(64,64,96,96,PixelFormats.Pbgra32);
        art.Render(layer);
        var pixels=new byte[64*64*4];
        art.CopyPixels(pixels,64*4,0);
        int red=0,blue=0;
        for (int i=0;i<pixels.Length;i+=4)
        {
            if (pixels[i+2]>160 && pixels[i]<100) red++;
            if (pixels[i]>200 && pixels[i+2]<160) blue++;
        }
        Check(red>50 && blue>20,"visible badge and progress pixels");
        activity.Show(default);
        layer.UpdateLayout();
        var clean=new RenderTargetBitmap(64,64,96,96,PixelFormats.Pbgra32);
        clean.Render(layer);
        clean.CopyPixels(pixels,64*4,0);
        Check(pixels.All(p=>p==0),"no stale badges");
        Check(!dock.IsVisible && !dock.Picker.IsVisible,"no desktop windows");
        Console.WriteLine($"PASS {checks} offline checks");
    }
}
