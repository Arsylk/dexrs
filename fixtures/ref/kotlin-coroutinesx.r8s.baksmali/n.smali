.class public final Ln;
.super Lc;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# instance fields
.field public final e:Ljava/lang/Thread;

.field public final f:Lx3;


# direct methods
.method public constructor <init>(Ll1;Ljava/lang/Thread;Lx3;)V
    .registers 5

    .line 1
    const/4 v0, 0x1

    .line 2
    invoke-direct {p0, p1, v0}, Lc;-><init>(Ll1;Z)V

    .line 3
    .line 4
    .line 5
    iput-object p2, p0, Ln;->e:Ljava/lang/Thread;

    .line 6
    .line 7
    iput-object p3, p0, Ln;->f:Lx3;

    .line 8
    .line 9
    return-void
.end method


# virtual methods
.method public final s(Ljava/lang/Object;)V
    .registers 2

    .line 1
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;

    .line 2
    .line 3
    .line 4
    move-result-object p1

    .line 5
    iget-object p0, p0, Ln;->e:Ljava/lang/Thread;

    .line 6
    .line 7
    invoke-static {p1, p0}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 8
    .line 9
    .line 10
    move-result p1

    .line 11
    if-nez p1, :cond_0

    .line 12
    .line 13
    invoke-static {p0}, Ljava/util/concurrent/locks/LockSupport;->unpark(Ljava/lang/Thread;)V

    .line 14
    .line 15
    .line 16
    :cond_0
    return-void
.end method
