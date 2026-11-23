.class public final Lf2;
.super Ln8;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lg5;


# instance fields
.field public final synthetic e:B

.field public f:I

.field public g:Z

.field public synthetic h:Ljava/lang/Object;


# direct methods
.method public synthetic constructor <init>(Lf1;)V
    .registers 3

    .line 10
    const/4 v0, 0x1

    iput-byte v0, p0, Lf2;->e:B

    invoke-direct {p0, p1}, Lg1;-><init>(Lf1;)V

    return-void
.end method

.method public constructor <init>(Ls;Lf1;)V
    .registers 4

    .line 1
    const/4 v0, 0x0

    .line 2
    iput-byte v0, p0, Lf2;->e:B

    .line 3
    .line 4
    iput-object p1, p0, Lf2;->h:Ljava/lang/Object;

    .line 5
    .line 6
    invoke-direct {p0, p2}, Lg1;-><init>(Lf1;)V

    .line 7
    .line 8
    .line 9
    return-void
.end method


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget-byte v0, p0, Lf2;->e:B

    .line 2
    .line 3
    sget-object v1, Lc9;->a:Lc9;

    .line 4
    .line 5
    packed-switch v0, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    check-cast p1, Le7;

    .line 9
    .line 10
    check-cast p2, Lf1;

    .line 11
    .line 12
    invoke-virtual {p0, p2, p1}, Lf2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    check-cast p0, Lf2;

    .line 17
    .line 18
    invoke-virtual {p0, v1}, Lf2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 19
    .line 20
    .line 21
    move-result-object p0

    .line 22
    return-object p0

    .line 23
    :pswitch_0
    check-cast p1, Lw1;

    .line 24
    .line 25
    check-cast p2, Lf1;

    .line 26
    .line 27
    invoke-virtual {p0, p2, p1}, Lf2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 28
    .line 29
    .line 30
    move-result-object p0

    .line 31
    check-cast p0, Lf2;

    .line 32
    .line 33
    invoke-virtual {p0, v1}, Lf2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 34
    .line 35
    .line 36
    move-result-object p0

    .line 37
    return-object p0

    .line 38
    nop

    .line 39
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method

.method public final e(Lf1;Ljava/lang/Object;)Lf1;
    .registers 4

    .line 1
    iget-byte v0, p0, Lf2;->e:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    new-instance p0, Lf2;

    .line 7
    .line 8
    invoke-direct {p0, p1}, Lf2;-><init>(Lf1;)V

    .line 9
    .line 10
    .line 11
    iput-object p2, p0, Lf2;->h:Ljava/lang/Object;

    .line 12
    .line 13
    return-object p0

    .line 14
    :pswitch_0
    new-instance p2, Lf2;

    .line 15
    .line 16
    iget-object p0, p0, Lf2;->h:Ljava/lang/Object;

    .line 17
    .line 18
    check-cast p0, Ls;

    .line 19
    .line 20
    invoke-direct {p2, p0, p1}, Lf2;-><init>(Ls;Lf1;)V

    .line 21
    .line 22
    .line 23
    return-object p2

    .line 24
    nop

    .line 25
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 10

    .line 1
    iget-byte v0, p0, Lf2;->e:B

    .line 2
    .line 3
    sget-object v1, Lc9;->a:Lc9;

    .line 4
    .line 5
    const/4 v2, 0x4

    .line 6
    const-string v3, "call to \'resume\' before \'invoke\' with coroutine"

    .line 7
    .line 8
    sget-object v4, Lx1;->b:Lx1;

    .line 9
    .line 10
    const/4 v5, 0x1

    .line 11
    const/4 v6, 0x0

    .line 12
    packed-switch v0, :pswitch_data_0

    .line 13
    .line 14
    .line 15
    iget-object v0, p0, Lf2;->h:Ljava/lang/Object;

    .line 16
    .line 17
    check-cast v0, Le7;

    .line 18
    .line 19
    iget-boolean v7, p0, Lf2;->g:Z

    .line 20
    .line 21
    if-eqz v7, :cond_1

    .line 22
    .line 23
    if-ne v7, v5, :cond_0

    .line 24
    .line 25
    iget v3, p0, Lf2;->f:I

    .line 26
    .line 27
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 28
    .line 29
    .line 30
    goto :goto_1

    .line 31
    :cond_0
    invoke-static {v3}, Lq;->a(Ljava/lang/String;)V

    .line 32
    .line 33
    .line 34
    move-object v1, v6

    .line 35
    goto :goto_2

    .line 36
    :cond_1
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    move v3, v5

    .line 40
    :goto_0
    if-ge v3, v2, :cond_3

    .line 41
    .line 42
    mul-int p1, v3, v3

    .line 43
    .line 44
    new-instance v6, Ljava/lang/Integer;

    .line 45
    .line 46
    invoke-direct {v6, p1}, Ljava/lang/Integer;-><init>(I)V

    .line 47
    .line 48
    .line 49
    iput-object v0, p0, Lf2;->h:Ljava/lang/Object;

    .line 50
    .line 51
    iput v3, p0, Lf2;->f:I

    .line 52
    .line 53
    iput-boolean v5, p0, Lf2;->g:Z

    .line 54
    .line 55
    iget-object p1, v0, Le7;->e:Ls;

    .line 56
    .line 57
    invoke-interface {p1, v6, p0}, Lv7;->q(Ljava/lang/Object;Ln8;)Ljava/lang/Object;

    .line 58
    .line 59
    .line 60
    move-result-object p1

    .line 61
    if-ne p1, v4, :cond_2

    .line 62
    .line 63
    move-object v1, v4

    .line 64
    goto :goto_2

    .line 65
    :cond_2
    :goto_1
    add-int/2addr v3, v5

    .line 66
    goto :goto_0

    .line 67
    :cond_3
    :goto_2
    return-object v1

    .line 68
    :pswitch_0
    iget-boolean v0, p0, Lf2;->g:Z

    .line 69
    .line 70
    if-eqz v0, :cond_5

    .line 71
    .line 72
    if-ne v0, v5, :cond_4

    .line 73
    .line 74
    iget v0, p0, Lf2;->f:I

    .line 75
    .line 76
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 77
    .line 78
    .line 79
    goto :goto_4

    .line 80
    :cond_4
    invoke-static {v3}, Lq;->a(Ljava/lang/String;)V

    .line 81
    .line 82
    .line 83
    move-object v1, v6

    .line 84
    goto :goto_5

    .line 85
    :cond_5
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 86
    .line 87
    .line 88
    move v0, v5

    .line 89
    :goto_3
    iget-object p1, p0, Lf2;->h:Ljava/lang/Object;

    .line 90
    .line 91
    check-cast p1, Ls;

    .line 92
    .line 93
    if-ge v0, v2, :cond_7

    .line 94
    .line 95
    new-instance v3, Ljava/lang/Integer;

    .line 96
    .line 97
    invoke-direct {v3, v0}, Ljava/lang/Integer;-><init>(I)V

    .line 98
    .line 99
    .line 100
    iput v0, p0, Lf2;->f:I

    .line 101
    .line 102
    iput-boolean v5, p0, Lf2;->g:Z

    .line 103
    .line 104
    invoke-interface {p1, v3, p0}, Lv7;->q(Ljava/lang/Object;Ln8;)Ljava/lang/Object;

    .line 105
    .line 106
    .line 107
    move-result-object p1

    .line 108
    if-ne p1, v4, :cond_6

    .line 109
    .line 110
    move-object v1, v4

    .line 111
    goto :goto_5

    .line 112
    :cond_6
    :goto_4
    add-int/2addr v0, v5

    .line 113
    goto :goto_3

    .line 114
    :cond_7
    invoke-virtual {p1, v6}, Ls;->h(Ljava/lang/Throwable;)Z

    .line 115
    .line 116
    .line 117
    :goto_5
    return-object v1

    .line 118
    nop

    .line 119
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_0
    .end packed-switch
.end method
