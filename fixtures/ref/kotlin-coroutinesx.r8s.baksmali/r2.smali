.class public final Lr2;
.super Ln8;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lg5;


# instance fields
.field public final synthetic e:B

.field public f:Z

.field public final synthetic g:Ljava/lang/Object;


# direct methods
.method public synthetic constructor <init>(Ljava/lang/Object;Lf1;B)V
    .registers 4

    .line 1
    iput-byte p3, p0, Lr2;->e:B

    .line 2
    .line 3
    iput-object p1, p0, Lr2;->g:Ljava/lang/Object;

    .line 4
    .line 5
    invoke-direct {p0, p2}, Lg1;-><init>(Lf1;)V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    iget-byte v0, p0, Lr2;->e:B

    .line 2
    .line 3
    sget-object v1, Lc9;->a:Lc9;

    .line 4
    .line 5
    check-cast p1, Lw1;

    .line 6
    .line 7
    check-cast p2, Lf1;

    .line 8
    .line 9
    packed-switch v0, :pswitch_data_0

    .line 10
    .line 11
    .line 12
    invoke-virtual {p0, p2, p1}, Lr2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 13
    .line 14
    .line 15
    move-result-object p0

    .line 16
    check-cast p0, Lr2;

    .line 17
    .line 18
    invoke-virtual {p0, v1}, Lr2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 19
    .line 20
    .line 21
    move-result-object p0

    .line 22
    return-object p0

    .line 23
    :pswitch_0
    invoke-virtual {p0, p2, p1}, Lr2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 24
    .line 25
    .line 26
    move-result-object p0

    .line 27
    check-cast p0, Lr2;

    .line 28
    .line 29
    invoke-virtual {p0, v1}, Lr2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 30
    .line 31
    .line 32
    move-result-object p0

    .line 33
    return-object p0

    .line 34
    :pswitch_1
    invoke-virtual {p0, p2, p1}, Lr2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 35
    .line 36
    .line 37
    move-result-object p0

    .line 38
    check-cast p0, Lr2;

    .line 39
    .line 40
    invoke-virtual {p0, v1}, Lr2;->h(Ljava/lang/Object;)Ljava/lang/Object;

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
    .registers 4

    .line 1
    iget-byte p2, p0, Lr2;->e:B

    .line 2
    .line 3
    iget-object p0, p0, Lr2;->g:Ljava/lang/Object;

    .line 4
    .line 5
    packed-switch p2, :pswitch_data_0

    .line 6
    .line 7
    .line 8
    new-instance p2, Lr2;

    .line 9
    .line 10
    check-cast p0, Lv6;

    .line 11
    .line 12
    const/4 v0, 0x2

    .line 13
    invoke-direct {p2, p0, p1, v0}, Lr2;-><init>(Ljava/lang/Object;Lf1;B)V

    .line 14
    .line 15
    .line 16
    return-object p2

    .line 17
    :pswitch_0
    new-instance p2, Lr2;

    .line 18
    .line 19
    check-cast p0, Ljava/util/List;

    .line 20
    .line 21
    const/4 v0, 0x1

    .line 22
    invoke-direct {p2, p0, p1, v0}, Lr2;-><init>(Ljava/lang/Object;Lf1;B)V

    .line 23
    .line 24
    .line 25
    return-object p2

    .line 26
    :pswitch_1
    new-instance p2, Lr2;

    .line 27
    .line 28
    check-cast p0, Ljava/util/List;

    .line 29
    .line 30
    const/4 v0, 0x0

    .line 31
    invoke-direct {p2, p0, p1, v0}, Lr2;-><init>(Ljava/lang/Object;Lf1;B)V

    .line 32
    .line 33
    .line 34
    return-object p2

    .line 35
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 9

    .line 1
    iget-byte v0, p0, Lr2;->e:B

    .line 2
    .line 3
    sget-object v1, Lc9;->a:Lc9;

    .line 4
    .line 5
    iget-object v2, p0, Lr2;->g:Ljava/lang/Object;

    .line 6
    .line 7
    const-string v3, "call to \'resume\' before \'invoke\' with coroutine"

    .line 8
    .line 9
    sget-object v4, Lx1;->b:Lx1;

    .line 10
    .line 11
    const/4 v5, 0x1

    .line 12
    const/4 v6, 0x0

    .line 13
    packed-switch v0, :pswitch_data_0

    .line 14
    .line 15
    .line 16
    iget-boolean v0, p0, Lr2;->f:Z

    .line 17
    .line 18
    if-eqz v0, :cond_1

    .line 19
    .line 20
    if-ne v0, v5, :cond_0

    .line 21
    .line 22
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 23
    .line 24
    .line 25
    goto :goto_0

    .line 26
    :cond_0
    invoke-static {v3}, Lq;->a(Ljava/lang/String;)V

    .line 27
    .line 28
    .line 29
    move-object p1, v6

    .line 30
    goto :goto_0

    .line 31
    :cond_1
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 32
    .line 33
    .line 34
    check-cast v2, Lv6;

    .line 35
    .line 36
    iput-boolean v5, p0, Lr2;->f:Z

    .line 37
    .line 38
    iget-object p1, v2, Lv6;->b:Lp2;

    .line 39
    .line 40
    new-instance v0, Lb2;

    .line 41
    .line 42
    const/4 v1, 0x3

    .line 43
    invoke-direct {v0, v6, v1}, Lb2;-><init>(Lf1;B)V

    .line 44
    .line 45
    .line 46
    invoke-static {p1, v0, p0}, Lc3;->c(Li4;Lg5;Lg1;)Ljava/lang/Object;

    .line 47
    .line 48
    .line 49
    move-result-object p1

    .line 50
    if-ne p1, v4, :cond_2

    .line 51
    .line 52
    move-object p1, v4

    .line 53
    :cond_2
    :goto_0
    return-object p1

    .line 54
    :pswitch_0
    check-cast v2, Ljava/util/List;

    .line 55
    .line 56
    iget-boolean v0, p0, Lr2;->f:Z

    .line 57
    .line 58
    if-eqz v0, :cond_4

    .line 59
    .line 60
    if-ne v0, v5, :cond_3

    .line 61
    .line 62
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 63
    .line 64
    .line 65
    goto :goto_1

    .line 66
    :cond_3
    invoke-static {v3}, Lq;->a(Ljava/lang/String;)V

    .line 67
    .line 68
    .line 69
    move-object v1, v6

    .line 70
    goto :goto_2

    .line 71
    :cond_4
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 72
    .line 73
    .line 74
    const-string p1, "b"

    .line 75
    .line 76
    invoke-interface {v2, p1}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 77
    .line 78
    .line 79
    iput-boolean v5, p0, Lr2;->f:Z

    .line 80
    .line 81
    invoke-static {p0}, Lc3;->j(Ln8;)Ljava/lang/Object;

    .line 82
    .line 83
    .line 84
    move-result-object p0

    .line 85
    if-ne p0, v4, :cond_5

    .line 86
    .line 87
    move-object v1, v4

    .line 88
    goto :goto_2

    .line 89
    :cond_5
    :goto_1
    const-string p0, "b2"

    .line 90
    .line 91
    invoke-interface {v2, p0}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 92
    .line 93
    .line 94
    :goto_2
    return-object v1

    .line 95
    :pswitch_1
    iget-boolean v0, p0, Lr2;->f:Z

    .line 96
    .line 97
    if-eqz v0, :cond_7

    .line 98
    .line 99
    if-ne v0, v5, :cond_6

    .line 100
    .line 101
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 102
    .line 103
    .line 104
    goto :goto_3

    .line 105
    :cond_6
    invoke-static {v3}, Lq;->a(Ljava/lang/String;)V

    .line 106
    .line 107
    .line 108
    move-object v1, v6

    .line 109
    goto :goto_4

    .line 110
    :cond_7
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 111
    .line 112
    .line 113
    iput-boolean v5, p0, Lr2;->f:Z

    .line 114
    .line 115
    const-wide/16 v5, 0x2

    .line 116
    .line 117
    invoke-static {v5, v6, p0}, Ly8;->b(JLg1;)Ljava/lang/Object;

    .line 118
    .line 119
    .line 120
    move-result-object p0

    .line 121
    if-ne p0, v4, :cond_8

    .line 122
    .line 123
    move-object v1, v4

    .line 124
    goto :goto_4

    .line 125
    :cond_8
    :goto_3
    check-cast v2, Ljava/util/List;

    .line 126
    .line 127
    const-string p0, "a"

    .line 128
    .line 129
    invoke-interface {v2, p0}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 130
    .line 131
    .line 132
    :goto_4
    return-object v1

    .line 133
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
