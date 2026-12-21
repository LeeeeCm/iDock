namespace IDock;

// One tracker per hidden surface. An exposed surface keeps its wider exit band.
internal struct EdgeIntent
{
    private int lastX, lastY;
    private bool sampled, pressedHere;
    private long? settledSince;

    internal bool Reveal(DockEdge edge, Display screen, PixelRect area, ReadOnlySpan<Display> displays,
        int x, int y, long now, bool maximized, bool pressed, bool exposed)
    {
        int band=screen.Px(6);
        bool physical=edge.Near(screen.Bounds,x,y,band);
        bool near=physical || edge.Near(area,x,y,band);
        int dx=sampled ? Math.Abs(x-lastX) : 0, dy=sampled ? Math.Abs(y-lastY) : 0;
        lastX=x;
        lastY=y;
        sampled=true;
        if (!near || exposed)
        {
            pressedHere=false;
            settledSince=null;
            return near;
        }

        bool seam=physical && Shared(edge,screen.Bounds,displays,x,y);
        if (!seam && !maximized) return true;
        if (pressed) pressedHere=true;
        // Don't pop up under a scrollbar drag, even when the button is released.
        if (pressedHere) return false;

        var bounds=physical ? screen.Bounds : area;
        int across=edge.IsSide() ? dx : dy;
        int along=edge.IsSide() ? dy : dx;
        bool sliding=across<band && along>screen.Px(2) && along>across;
        bool exact=edge.Near(bounds,x,y,1);
        // A deliberate push to an outside edge wins on the first pointer tick.
        if (!seam && exact && !sliding && (across>0 || !settledSince.HasValue)) return true;

        // The rest of the old 6-DIP band is only for keeping an open Dock alive.
        if (!seam && !edge.Near(bounds,x,y,screen.Px(3)))
        {
            settledSince=null;
            return false;
        }
        if (settledSince==null || across>0 || along>screen.Px(1)) settledSince=now;
        return now-settledSince.Value>=40;
    }

    // Test the pixel immediately across the edge, not the entire side of a
    // monitor. Staggered displays often leave part of that side unobstructed.
    private static bool Shared(DockEdge edge, PixelRect bounds, ReadOnlySpan<Display> displays, int x, int y)
    {
        switch (edge)
        {
            case DockEdge.Left: x=bounds.Left-1; break;
            case DockEdge.Right: x=bounds.Right; break;
            case DockEdge.Top: y=bounds.Top-1; break;
            default: y=bounds.Bottom; break;
        }
        foreach (var display in displays)
        {
            var b=display.Bounds;
            if (x>=b.Left && x<b.Right && y>=b.Top && y<b.Bottom) return true;
        }
        return false;
    }
}
