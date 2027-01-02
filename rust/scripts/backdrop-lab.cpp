// Standalone Windows SDK probe. Does not link to or alter iDock.
#define NOMINMAX
#include <windows.h>
#include <dwmapi.h>
#include <DispatcherQueue.h>
#include <windows.ui.composition.interop.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.Composition.Desktop.h>
#include <winrt/Windows.Foundation.Numerics.h>
#include <algorithm>
#include <chrono>
#include <cstdio>
#include <vector>

using namespace winrt;
using namespace winrt::Windows::UI::Composition;
using Clock = std::chrono::steady_clock;
static void pump(int ms) {
    const auto until = Clock::now() + std::chrono::milliseconds(ms);
    MSG msg{};
    do {
        while (PeekMessage(&msg, nullptr, 0, 0, PM_REMOVE)) DispatchMessage(&msg);
        MsgWaitForMultipleObjects(0, nullptr, FALSE, 4, QS_ALLINPUT);
    } while (Clock::now() < until);
}
struct Window {
    HWND h;
    ~Window() { if (h) DestroyWindow(h); }
};
static void fill(HWND h, COLORREF color) {
    auto dc = GetDC(h);
    RECT r{};
    GetClientRect(h, &r);
    SetDCBrushColor(dc, color);
    FillRect(dc, &r, (HBRUSH)GetStockObject(DC_BRUSH));
    ReleaseDC(h, dc);
}
static COLORREF pixel(int x, int y) {
    auto dc=GetDC(nullptr);
    auto value=GetPixel(dc,x,y);
    ReleaseDC(nullptr,dc);
    if (value==CLR_INVALID) throw hresult_error(E_FAIL);
    return value;
}
static void probe(Compositor const& compositor, RECT r, bool layered) {
    int x=(r.left+r.right)/2, y=(r.top+r.bottom)/2;
    DWORD ex=WS_EX_NOACTIVATE|WS_EX_TOPMOST|WS_EX_TOOLWINDOW;
    Window bg{CreateWindowExW(ex,L"STATIC",L"",WS_POPUP,x-240,y-90,480,180,nullptr,nullptr,nullptr,nullptr)};
    Window plate{CreateWindowExW(ex|WS_EX_NOREDIRECTIONBITMAP|(layered ? WS_EX_LAYERED|WS_EX_TRANSPARENT : 0),L"STATIC",L"",WS_POPUP,x-220,y-70,440,140,nullptr,nullptr,nullptr,nullptr)};
    if (!bg.h || !plate.h) throw_last_error();
    if(layered && !SetLayeredWindowAttributes(plate.h,0,255,LWA_ALPHA)) throw_last_error();
    printf("layered=%d ",layered);
    BOOL yes=TRUE;
    check_hresult(DwmSetWindowAttribute(plate.h,DWMWA_USE_HOSTBACKDROPBRUSH,&yes,sizeof yes));
    auto desktop=compositor.as<ABI::Windows::UI::Composition::Desktop::ICompositorDesktopInterop>();
    Desktop::DesktopWindowTarget target{nullptr};
    check_hresult(desktop->CreateDesktopWindowTarget(plate.h,!layered,
        reinterpret_cast<ABI::Windows::UI::Composition::Desktop::IDesktopWindowTarget**>(put_abi(target))));
    auto visual=compositor.CreateSpriteVisual();
    visual.Size({440,140});
    visual.Brush(compositor.CreateColorBrush({255,180,42,81}));
    target.Root(visual);
    ShowWindow(bg.h,SW_SHOWNOACTIVATE);
    ShowWindow(plate.h,SW_SHOWNOACTIVATE);
    pump(200);
    auto control=pixel(x,y);
    visual.Brush(compositor.CreateHostBackdropBrush());
    fill(bg.h,RGB(28,48,90));
    pump(300);
    auto reference=pixel(x-230,y);
    auto dark=pixel(x,y);
    auto start=Clock::now();
    fill(bg.h,RGB(228,240,250));
    COLORREF light=dark;
    while (Clock::now()-start<std::chrono::milliseconds(500)) {
        pump(5);
        light=pixel(x,y);
        if (int(GetRValue(light))-GetRValue(dark)>50) break;
    }
    auto latency=std::chrono::duration<double,std::milli>(Clock::now()-start).count();
    auto after=pixel(x-230,y);
    printf("control_red=%u bg_red=%u->%u ",GetRValue(control),GetRValue(reference),GetRValue(after));
    auto affinity=SetWindowDisplayAffinity(plate.h,WDA_EXCLUDEFROMCAPTURE);
    DWORD flags=0;
    GetWindowDisplayAffinity(plate.h,&flags);
    pump(100);
    printf("excluded_probe_red=%u ",GetRValue(pixel(x,y)));
    std::vector<double> waits;
    for (int i=0;i<60;i++) {
        auto t=Clock::now();
        fill(bg.h,RGB(30+i*3,65,150));
        check_hresult(DwmFlush());
        waits.push_back(std::chrono::duration<double,std::milli>(Clock::now()-t).count());
    }
    std::sort(waits.begin(),waits.end());
    printf("dpi=%u changed=%d response_or_timeout_ms=%.2f red=%u->%u excluded=%d DwmFlush_median_ms=%.2f p95_ms=%.2f\n",
        GetDpiForWindow(plate.h),int(GetRValue(light))-GetRValue(dark)>50,latency,
        GetRValue(dark),GetRValue(light),affinity && flags==WDA_EXCLUDEFROMCAPTURE,(waits[29]+waits[30])/2,waits[56]);
    fflush(stdout);
    pump(1000);
    target.Root(nullptr);
}
int main() try {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    init_apartment(apartment_type::single_threaded);
    winrt::Windows::System::DispatcherQueueController queue{nullptr};
    check_hresult(CreateDispatcherQueueController({sizeof(DispatcherQueueOptions),DQTYPE_THREAD_CURRENT,DQTAT_COM_NONE},
        reinterpret_cast<ABI::Windows::System::IDispatcherQueueController**>(put_abi(queue))));
    Compositor compositor;
    std::vector<RECT> screens;
    EnumDisplayMonitors(nullptr,nullptr,[](HMONITOR,HDC,LPRECT rect,LPARAM p)->BOOL {
        reinterpret_cast<std::vector<RECT>*>(p)->push_back(*rect);return TRUE;
    },reinterpret_cast<LPARAM>(&screens));
    for (auto r:screens) for(bool layered : {false,true}) probe(compositor,r,layered);
    return screens.empty();
} catch (hresult_error const& e) {
    fprintf(stderr,"Host backdrop unavailable HRESULT=%08X\n",unsigned(e.code().value));
    return 1;
}
