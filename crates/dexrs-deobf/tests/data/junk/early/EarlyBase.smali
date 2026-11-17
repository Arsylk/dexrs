.class public Lj/EarlyBase;
.super Ljava/lang/Object;

# Initialising j/Early first initialises this superclass, whose <clinit> calls Early.r()
# while Early is in progress: r() reads Early.$o before Early's <clinit> stores 1 into it,
# so it sees the default 0 (even).

.method static constructor <clinit>()V
    .registers 1
    invoke-static {}, Lj/Early;->r()I
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
