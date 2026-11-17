.class public final Lsg/Spin;
.super Ljava/lang/Object;

# A hostile constructor: it loops 2^30 times. SpinHost's <clinit> builds one; the scan's
# simulation does not run it (Spin's initialisation is not known init-pure then), and the
# merge's construction runs out of its own fuel.

.field n:I

.method constructor <init>()V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const/4 v0, 0x0
    const/high16 v1, 0x40000000
    :head
    if-ge v0, v1, :done
    add-int/lit8 v0, v0, 0x1
    goto :head
    :done
    iput v0, p0, Lsg/Spin;->n:I
    return-void
.end method
