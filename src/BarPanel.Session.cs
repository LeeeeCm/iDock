using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace IDock;

internal partial class BarPanel
{
    private SessionAction? requestedPower;
    private bool sendingPower;
    private bool CanRequestPower=>page==PanelPage.Start && !closing && IsVisible && IsHitTestVisible &&
        !lifetime.IsCancellationRequested && !sendingPower;

    private void ResetPower()
    {
        requestedPower=null;
        sendingPower=false;
        PowerStrip.Visibility=Visibility.Collapsed;
        PowerPrompt.Visibility=Visibility.Collapsed;
        PowerChoices.Visibility=Visibility.Visible;
        PowerStrip.IsEnabled=Scroll.IsEnabled=true;
    }

    private void ShowPowerPrompt(bool show)
    {
        Scroll.IsEnabled=!show;
        PowerChoices.Visibility=show ? Visibility.Collapsed : Visibility.Visible;
        PowerPrompt.Visibility=show ? Visibility.Visible : Visibility.Collapsed;
        FrameworkElement content=show ? PowerPrompt : PowerChoices;
        if (Motion)
        {
            var offset=new TranslateTransform();
            content.RenderTransform=offset;
            offset.BeginAnimation(TranslateTransform.YProperty,Ease(show?4:-4,0,155));
            content.BeginAnimation(OpacityProperty,Ease(.25,1,140));
        }
        if(show) CancelPower.Focus();
    }

    private void RestartClick(object sender,RoutedEventArgs e)=>AskPower(SessionAction.Restart);
    private void ShutDownClick(object sender,RoutedEventArgs e)=>AskPower(SessionAction.ShutDown);
    private void LockClick(object sender,RoutedEventArgs e)
    {
        if (CanRequestPower && PowerChoices.IsVisible) SendPower(SessionAction.Lock);
    }

    private void SleepClick(object sender,RoutedEventArgs e)
    {
        if (CanRequestPower && PowerChoices.IsVisible) SendPower(SessionAction.Sleep);
    }

    private void AskPower(SessionAction action)
    {
        if (!CanRequestPower || !PowerChoices.IsVisible) return;
        requestedPower=action;
        string title=action==SessionAction.Restart ? "确认重启" : "确认关机";
        ConfirmPower.Content=title;
        AutomationProperties.SetName(ConfirmPower,title);
        ConfirmPower.Visibility=Visibility.Visible;
        CancelPower.Content="取消";
        PowerMessage.Text="请先保存未完成的工作";
        ShowPowerPrompt(true);
    }

    private void CancelPowerClick(object sender,RoutedEventArgs e)=>CancelPowerPrompt();
    private void CancelPowerPrompt()
    {
        if (!CanRequestPower || !PowerPrompt.IsVisible) return;
        Button origin=requestedPower switch
        {
            SessionAction.Restart=>RestartSession, SessionAction.ShutDown=>ShutDownSession,
            SessionAction.Sleep=>SleepSession, _=>LockSession
        };
        requestedPower=null;
        ShowPowerPrompt(false);
        origin.Focus();
    }

    private void ConfirmClick(object sender,RoutedEventArgs e)
    {
        if (!CanRequestPower || !PowerPrompt.IsVisible || !ConfirmPower.IsVisible ||
            requestedPower is not (SessionAction.Restart or SessionAction.ShutDown)) return;
        SendPower(requestedPower.Value);
    }

    private async void SendPower(SessionAction action)
    {
        var token=lifetime.Token;
        sendingPower=true;
        requestedPower=null;
        PowerStrip.IsEnabled=false;
        bool accepted=await host.SessionCommand(action);
        if(token.IsCancellationRequested || closing) return;
        if(accepted) { ExitPanel(); return; }
        sendingPower=false;
        PowerStrip.IsEnabled=true;
        ConfirmPower.Visibility=Visibility.Collapsed;
        requestedPower=action;
        PowerMessage.Text=action==SessionAction.Sleep ? "无法睡眠，请检查电源设置或权限" : "系统未能执行此操作，请检查权限";
        CancelPower.Content="返回";
        ShowPowerPrompt(true);
    }
}
