.class public final Lh6;
.super Lf6;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"


# instance fields
.field public final f:Lj6;

.field public final g:Li6;

.field public final h:Li0;

.field public final i:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Lj6;Li6;Li0;Ljava/lang/Object;)V
    .registers 5

    .line 1
    invoke-direct {p0}, Lo6;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lh6;->f:Lj6;

    .line 5
    .line 6
    iput-object p2, p0, Lh6;->g:Li6;

    .line 7
    .line 8
    iput-object p3, p0, Lh6;->h:Li0;

    .line 9
    .line 10
    iput-object p4, p0, Lh6;->i:Ljava/lang/Object;

    .line 11
    .line 12
    return-void
.end method


# virtual methods
.method public final m()Z
    .registers 1

    .line 1
    const/4 p0, 0x0

    .line 2
    return p0
.end method

.method public final n(Ljava/lang/Throwable;)V
    .registers 7

    .line 1
    sget-boolean p1, La3;->a:Z

    .line 2
    .line 3
    iget-object p1, p0, Lh6;->h:Li0;

    .line 4
    .line 5
    invoke-static {p1}, Lj6;->J(Lo6;)Li0;

    .line 6
    .line 7
    .line 8
    move-result-object v0

    .line 9
    iget-object v1, p0, Lh6;->f:Lj6;

    .line 10
    .line 11
    iget-object v2, p0, Lh6;->g:Li6;

    .line 12
    .line 13
    iget-object p0, p0, Lh6;->i:Ljava/lang/Object;

    .line 14
    .line 15
    if-eqz v0, :cond_0

    .line 16
    .line 17
    invoke-virtual {v1, v2, v0, p0}, Lj6;->S(Li6;Li0;Ljava/lang/Object;)Z

    .line 18
    .line 19
    .line 20
    move-result v0

    .line 21
    if-nez v0, :cond_1

    .line 22
    .line 23
    :cond_0
    iget-object v0, v2, Li6;->b:Lx6;

    .line 24
    .line 25
    new-instance v3, Lm6;

    .line 26
    .line 27
    const/4 v4, 0x2

    .line 28
    invoke-direct {v3, v4}, Lm6;-><init>(I)V

    .line 29
    .line 30
    .line 31
    invoke-virtual {v0, v3, v4}, Lo6;->e(Lo6;I)Z

    .line 32
    .line 33
    .line 34
    invoke-static {p1}, Lj6;->J(Lo6;)Li0;

    .line 35
    .line 36
    .line 37
    move-result-object p1

    .line 38
    if-eqz p1, :cond_2

    .line 39
    .line 40
    invoke-virtual {v1, v2, p1, p0}, Lj6;->S(Li6;Li0;Ljava/lang/Object;)Z

    .line 41
    .line 42
    .line 43
    move-result p1

    .line 44
    if-eqz p1, :cond_2

    .line 45
    .line 46
    :cond_1
    return-void

    .line 47
    :cond_2
    invoke-virtual {v1, v2, p0}, Lj6;->z(Li6;Ljava/lang/Object;)Ljava/lang/Object;

    .line 48
    .line 49
    .line 50
    move-result-object p0

    .line 51
    invoke-virtual {v1, p0}, Lj6;->s(Ljava/lang/Object;)V

    .line 52
    .line 53
    .line 54
    return-void
.end method
