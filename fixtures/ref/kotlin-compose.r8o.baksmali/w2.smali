.class public final Lw2;
.super Lu2;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public final e:Ly2;

.field public final f:Lx2;

.field public final g:Lp;

.field public final h:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Ly2;Lx2;Lp;Ljava/lang/Object;)V
    .registers 5

    .line 1
    invoke-direct {p0}, Li3;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lw2;->e:Ly2;

    .line 5
    .line 6
    iput-object p2, p0, Lw2;->f:Lx2;

    .line 7
    .line 8
    iput-object p3, p0, Lw2;->g:Lp;

    .line 9
    .line 10
    iput-object p4, p0, Lw2;->h:Ljava/lang/Object;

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
    sget-boolean p1, Li1;->a:Z

    .line 2
    .line 3
    iget-object p1, p0, Lw2;->g:Lp;

    .line 4
    .line 5
    invoke-static {p1}, Ly2;->s(Li3;)Lp;

    .line 6
    .line 7
    .line 8
    move-result-object v0

    .line 9
    iget-object v1, p0, Lw2;->e:Ly2;

    .line 10
    .line 11
    iget-object v2, p0, Lw2;->f:Lx2;

    .line 12
    .line 13
    iget-object p0, p0, Lw2;->h:Ljava/lang/Object;

    .line 14
    .line 15
    if-eqz v0, :cond_0

    .line 16
    .line 17
    invoke-virtual {v1, v2, v0, p0}, Ly2;->z(Lx2;Lp;Ljava/lang/Object;)Z

    .line 18
    .line 19
    .line 20
    move-result v0

    .line 21
    if-nez v0, :cond_1

    .line 22
    .line 23
    :cond_0
    iget-object v0, v2, Lx2;->a:Lc4;

    .line 24
    .line 25
    new-instance v3, Lg3;

    .line 26
    .line 27
    const/4 v4, 0x2

    .line 28
    invoke-direct {v3, v4}, Lg3;-><init>(I)V

    .line 29
    .line 30
    .line 31
    invoke-virtual {v0, v3, v4}, Li3;->e(Li3;I)Z

    .line 32
    .line 33
    .line 34
    invoke-static {p1}, Ly2;->s(Li3;)Lp;

    .line 35
    .line 36
    .line 37
    move-result-object p1

    .line 38
    if-eqz p1, :cond_2

    .line 39
    .line 40
    invoke-virtual {v1, v2, p1, p0}, Ly2;->z(Lx2;Lp;Ljava/lang/Object;)Z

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
    invoke-virtual {v1, v2, p0}, Ly2;->m(Lx2;Ljava/lang/Object;)Ljava/lang/Object;

    .line 48
    .line 49
    .line 50
    return-void
.end method
