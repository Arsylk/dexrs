.class public final Lc2;
.super Ln8;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lg5;


# instance fields
.field public final synthetic e:B

.field public f:Z


# direct methods
.method public synthetic constructor <init>(Lf1;B)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lc2;->e:B

    .line 2
    .line 3
    invoke-direct {p0, p1}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4

    .line 1
    iget-byte p0, p0, Lc2;->e:B

    .line 2
    .line 3
    sget-object v0, Lc9;->a:Lc9;

    .line 4
    .line 5
    check-cast p1, Lw1;

    .line 6
    .line 7
    check-cast p2, Lf1;

    .line 8
    .line 9
    packed-switch p0, :pswitch_data_0

    .line 10
    .line 11
    .line 12
    new-instance p0, Lc2;

    .line 13
    .line 14
    const/4 p1, 0x2

    .line 15
    invoke-direct {p0, p2, p1}, Lc2;-><init>(Lf1;B)V

    .line 16
    .line 17
    .line 18
    invoke-virtual {p0, v0}, Lc2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 19
    .line 20
    .line 21
    move-result-object p0

    .line 22
    return-object p0

    .line 23
    :pswitch_0
    new-instance p0, Lc2;

    .line 24
    .line 25
    const/4 p1, 0x1

    .line 26
    invoke-direct {p0, p2, p1}, Lc2;-><init>(Lf1;B)V

    .line 27
    .line 28
    .line 29
    invoke-virtual {p0, v0}, Lc2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 30
    .line 31
    .line 32
    move-result-object p0

    .line 33
    return-object p0

    .line 34
    :pswitch_1
    new-instance p0, Lc2;

    .line 35
    .line 36
    const/4 p1, 0x0

    .line 37
    invoke-direct {p0, p2, p1}, Lc2;-><init>(Lf1;B)V

    .line 38
    .line 39
    .line 40
    invoke-virtual {p0, v0}, Lc2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 41
    .line 42
    .line 43
    move-result-object p0

    .line 44
    return-object p0

    .line 45
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final e(Lf1;Ljava/lang/Object;)Lf1;
    .registers 3

    .line 1
    iget-byte p0, p0, Lc2;->e:B

    .line 2
    .line 3
    packed-switch p0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    new-instance p0, Lc2;

    .line 7
    .line 8
    const/4 p2, 0x2

    .line 9
    invoke-direct {p0, p1, p2}, Lc2;-><init>(Lf1;B)V

    .line 10
    .line 11
    .line 12
    return-object p0

    .line 13
    :pswitch_0
    new-instance p0, Lc2;

    .line 14
    .line 15
    const/4 p2, 0x1

    .line 16
    invoke-direct {p0, p1, p2}, Lc2;-><init>(Lf1;B)V

    .line 17
    .line 18
    .line 19
    return-object p0

    .line 20
    :pswitch_1
    new-instance p0, Lc2;

    .line 21
    .line 22
    const/4 p2, 0x0

    .line 23
    invoke-direct {p0, p1, p2}, Lc2;-><init>(Lf1;B)V

    .line 24
    .line 25
    .line 26
    return-object p0

    .line 27
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 9

    .line 1
    iget-byte v0, p0, Lc2;->e:B

    .line 2
    .line 3
    const-wide/16 v1, 0x1

    .line 4
    .line 5
    const/4 v3, 0x0

    .line 6
    const-string v4, "call to \'resume\' before \'invoke\' with coroutine"

    .line 7
    .line 8
    sget-object v5, Lx1;->b:Lx1;

    .line 9
    .line 10
    const/4 v6, 0x1

    .line 11
    packed-switch v0, :pswitch_data_0

    .line 12
    .line 13
    .line 14
    iget-boolean v0, p0, Lc2;->f:Z

    .line 15
    .line 16
    if-eqz v0, :cond_1

    .line 17
    .line 18
    if-ne v0, v6, :cond_0

    .line 19
    .line 20
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 21
    .line 22
    .line 23
    goto :goto_0

    .line 24
    :cond_0
    invoke-static {v4}, Lq;->a(Ljava/lang/String;)V

    .line 25
    .line 26
    .line 27
    goto :goto_1

    .line 28
    :cond_1
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 29
    .line 30
    .line 31
    iput-boolean v6, p0, Lc2;->f:Z

    .line 32
    .line 33
    const-wide/16 v0, 0x2710

    .line 34
    .line 35
    invoke-static {v0, v1, p0}, Ly8;->b(JLg1;)Ljava/lang/Object;

    .line 36
    .line 37
    .line 38
    move-result-object p0

    .line 39
    if-ne p0, v5, :cond_2

    .line 40
    .line 41
    move-object v3, v5

    .line 42
    goto :goto_1

    .line 43
    :cond_2
    :goto_0
    const-string v3, "slow"

    .line 44
    .line 45
    :goto_1
    return-object v3

    .line 46
    :pswitch_0
    iget-boolean v0, p0, Lc2;->f:Z

    .line 47
    .line 48
    if-eqz v0, :cond_4

    .line 49
    .line 50
    if-ne v0, v6, :cond_3

    .line 51
    .line 52
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 53
    .line 54
    .line 55
    goto :goto_2

    .line 56
    :cond_3
    invoke-static {v4}, Lq;->a(Ljava/lang/String;)V

    .line 57
    .line 58
    .line 59
    goto :goto_3

    .line 60
    :cond_4
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 61
    .line 62
    .line 63
    iput-boolean v6, p0, Lc2;->f:Z

    .line 64
    .line 65
    invoke-static {v1, v2, p0}, Ly8;->b(JLg1;)Ljava/lang/Object;

    .line 66
    .line 67
    .line 68
    move-result-object p0

    .line 69
    if-ne p0, v5, :cond_5

    .line 70
    .line 71
    move-object v3, v5

    .line 72
    goto :goto_3

    .line 73
    :cond_5
    :goto_2
    const-string v3, "fast"

    .line 74
    .line 75
    :goto_3
    return-object v3

    .line 76
    :pswitch_1
    iget-boolean v0, p0, Lc2;->f:Z

    .line 77
    .line 78
    if-eqz v0, :cond_7

    .line 79
    .line 80
    if-ne v0, v6, :cond_6

    .line 81
    .line 82
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 83
    .line 84
    .line 85
    goto :goto_4

    .line 86
    :cond_6
    invoke-static {v4}, Lq;->a(Ljava/lang/String;)V

    .line 87
    .line 88
    .line 89
    goto :goto_5

    .line 90
    :cond_7
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 91
    .line 92
    .line 93
    iput-boolean v6, p0, Lc2;->f:Z

    .line 94
    .line 95
    invoke-static {v1, v2, p0}, Ly8;->b(JLg1;)Ljava/lang/Object;

    .line 96
    .line 97
    .line 98
    move-result-object p0

    .line 99
    if-ne p0, v5, :cond_8

    .line 100
    .line 101
    move-object v3, v5

    .line 102
    goto :goto_5

    .line 103
    :cond_8
    :goto_4
    new-instance v3, Ljava/lang/Integer;

    .line 104
    .line 105
    invoke-direct {v3, v6}, Ljava/lang/Integer;-><init>(I)V

    .line 106
    .line 107
    .line 108
    :goto_5
    return-object v3

    .line 109
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
