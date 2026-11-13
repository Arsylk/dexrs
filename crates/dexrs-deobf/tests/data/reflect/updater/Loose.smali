# An updater of unknown origin (a parameter): volatile instance fields only (P18).
.class public final Lp/Loose;
.super Ljava/lang/Object;

.field static final K:I = 0x3
.field static L:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x6
    sput v0, Lp/Loose;->L:I
    return-void
.end method

.method public static set(Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;Ljava/lang/Object;)V
    .registers 3
    const/4 v0, 0x1
    invoke-virtual {p0, p1, v0}, Ljava/util/concurrent/atomic/AtomicIntegerFieldUpdater;->set(Ljava/lang/Object;I)V
    return-void
.end method
