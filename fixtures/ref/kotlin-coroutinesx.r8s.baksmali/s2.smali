.class public final Ls2;
.super Ln8;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lg5;


# instance fields
.field public e:Lc6;

.field public f:B

.field public synthetic g:Ljava/lang/Object;

.field public final synthetic h:Ljava/util/List;


# direct methods
.method public constructor <init>(Ljava/util/List;Lf1;)V
    .registers 3

    .line 1
    iput-object p1, p0, Ls2;->h:Ljava/util/List;

    .line 2
    .line 3
    invoke-direct {p0, p2}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Lw1;

    .line 2
    .line 3
    check-cast p2, Lf1;

    .line 4
    .line 5
    invoke-virtual {p0, p2, p1}, Ls2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p0, Ls2;

    .line 10
    .line 11
    sget-object p1, Lc9;->a:Lc9;

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Ls2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method

.method public final e(Lf1;Ljava/lang/Object;)Lf1;
    .registers 4

    .line 1
    new-instance v0, Ls2;

    .line 2
    .line 3
    iget-object p0, p0, Ls2;->h:Ljava/util/List;

    .line 4
    .line 5
    invoke-direct {v0, p0, p1}, Ls2;-><init>(Ljava/util/List;Lf1;)V

    .line 6
    .line 7
    .line 8
    iput-object p2, v0, Ls2;->g:Ljava/lang/Object;

    .line 9
    .line 10
    return-object v0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 10

    .line 1
    iget-object v0, p0, Ls2;->g:Ljava/lang/Object;

    .line 2
    .line 3
    check-cast v0, Lw1;

    .line 4
    .line 5
    iget-byte v1, p0, Ls2;->f:B

    .line 6
    .line 7
    const/4 v2, 0x2

    .line 8
    const/4 v3, 0x1

    .line 9
    iget-object v4, p0, Ls2;->h:Ljava/util/List;

    .line 10
    .line 11
    const/4 v5, 0x0

    .line 12
    sget-object v6, Lx1;->b:Lx1;

    .line 13
    .line 14
    if-eqz v1, :cond_2

    .line 15
    .line 16
    if-eq v1, v3, :cond_1

    .line 17
    .line 18
    if-ne v1, v2, :cond_0

    .line 19
    .line 20
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 21
    .line 22
    .line 23
    goto :goto_1

    .line 24
    :cond_0
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 25
    .line 26
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 27
    .line 28
    .line 29
    return-object v5

    .line 30
    :cond_1
    iget-object v0, p0, Ls2;->e:Lc6;

    .line 31
    .line 32
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 33
    .line 34
    .line 35
    goto :goto_0

    .line 36
    :cond_2
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    new-instance p1, Lr2;

    .line 40
    .line 41
    const/4 v1, 0x0

    .line 42
    invoke-direct {p1, v4, v5, v1}, Lr2;-><init>(Ljava/lang/Object;Lf1;B)V

    .line 43
    .line 44
    .line 45
    const/4 v1, 0x3

    .line 46
    invoke-static {v0, v5, p1, v1}, Lw5;->f(Lw1;Ls1;Lg5;I)Lc8;

    .line 47
    .line 48
    .line 49
    move-result-object p1

    .line 50
    new-instance v1, Ls1;

    .line 51
    .line 52
    const-string v7, "b"

    .line 53
    .line 54
    invoke-direct {v1, v7}, Ls1;-><init>(Ljava/lang/String;)V

    .line 55
    .line 56
    .line 57
    new-instance v7, Lr2;

    .line 58
    .line 59
    invoke-direct {v7, v4, v5, v3}, Lr2;-><init>(Ljava/lang/Object;Lf1;B)V

    .line 60
    .line 61
    .line 62
    invoke-static {v0, v1, v7, v2}, Lw5;->f(Lw1;Ls1;Lg5;I)Lc8;

    .line 63
    .line 64
    .line 65
    move-result-object v0

    .line 66
    iput-object v5, p0, Ls2;->g:Ljava/lang/Object;

    .line 67
    .line 68
    iput-object v0, p0, Ls2;->e:Lc6;

    .line 69
    .line 70
    iput-byte v3, p0, Ls2;->f:B

    .line 71
    .line 72
    invoke-virtual {p1, p0}, Lj6;->e(Ln8;)Ljava/lang/Object;

    .line 73
    .line 74
    .line 75
    move-result-object p1

    .line 76
    if-eq p1, v6, :cond_3

    .line 77
    .line 78
    :goto_0
    iput-object v5, p0, Ls2;->g:Ljava/lang/Object;

    .line 79
    .line 80
    iput-object v5, p0, Ls2;->e:Lc6;

    .line 81
    .line 82
    iput-byte v2, p0, Ls2;->f:B

    .line 83
    .line 84
    invoke-interface {v0, p0}, Lc6;->e(Ln8;)Ljava/lang/Object;

    .line 85
    .line 86
    .line 87
    move-result-object p0

    .line 88
    if-ne p0, v6, :cond_4

    .line 89
    .line 90
    :cond_3
    return-object v6

    .line 91
    :cond_4
    :goto_1
    invoke-interface {v4}, Ljava/util/List;->size()I

    .line 92
    .line 93
    .line 94
    move-result p0

    .line 95
    new-instance p1, Ljava/lang/Integer;

    .line 96
    .line 97
    invoke-direct {p1, p0}, Ljava/lang/Integer;-><init>(I)V

    .line 98
    .line 99
    .line 100
    return-object p1
.end method
