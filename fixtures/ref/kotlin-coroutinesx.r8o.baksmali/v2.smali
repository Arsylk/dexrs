.class public final Lv2;
.super Ln8;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lg5;


# instance fields
.field public e:Lv6;

.field public f:Lg3;

.field public g:B

.field public h:I

.field public i:B

.field public synthetic j:Ljava/lang/Object;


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
    invoke-virtual {p0, p2, p1}, Lv2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p0, Lv2;

    .line 10
    .line 11
    sget-object p1, Lc9;->a:Lc9;

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Lv2;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 14
    .line 15
    .line 16
    move-result-object p0

    .line 17
    return-object p0
.end method

.method public final e(Lf1;Ljava/lang/Object;)Lf1;
    .registers 3

    .line 1
    new-instance p0, Lv2;

    .line 2
    .line 3
    invoke-direct {p0, p1}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    iput-object p2, p0, Lv2;->j:Ljava/lang/Object;

    .line 7
    .line 8
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 11

    .line 1
    iget-object v0, p0, Lv2;->j:Ljava/lang/Object;

    .line 2
    .line 3
    check-cast v0, Lw1;

    .line 4
    .line 5
    iget-byte v1, p0, Lv2;->i:B

    .line 6
    .line 7
    const/4 v2, 0x2

    .line 8
    const/4 v3, 0x0

    .line 9
    const/4 v4, 0x1

    .line 10
    if-eqz v1, :cond_2

    .line 11
    .line 12
    if-eq v1, v4, :cond_1

    .line 13
    .line 14
    if-ne v1, v2, :cond_0

    .line 15
    .line 16
    iget-object p0, p0, Lv2;->e:Lv6;

    .line 17
    .line 18
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 19
    .line 20
    .line 21
    goto :goto_2

    .line 22
    :cond_0
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 23
    .line 24
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 25
    .line 26
    .line 27
    return-object v3

    .line 28
    :cond_1
    iget v0, p0, Lv2;->h:I

    .line 29
    .line 30
    iget-byte v1, p0, Lv2;->g:B

    .line 31
    .line 32
    iget-object v5, p0, Lv2;->f:Lg3;

    .line 33
    .line 34
    iget-object v6, p0, Lv2;->e:Lv6;

    .line 35
    .line 36
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 37
    .line 38
    .line 39
    move-object p1, v6

    .line 40
    goto :goto_1

    .line 41
    :cond_2
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 42
    .line 43
    .line 44
    new-instance p1, Lv6;

    .line 45
    .line 46
    invoke-direct {p1}, Lv6;-><init>()V

    .line 47
    .line 48
    .line 49
    new-instance v1, Lr2;

    .line 50
    .line 51
    invoke-direct {v1, p1, v3, v2}, Lr2;-><init>(Ljava/lang/Object;Lf1;B)V

    .line 52
    .line 53
    .line 54
    invoke-static {v0, v1}, Lw5;->b(Lw1;Lg5;)Lg3;

    .line 55
    .line 56
    .line 57
    move-result-object v0

    .line 58
    const/4 v1, 0x3

    .line 59
    const/4 v5, 0x0

    .line 60
    move v8, v5

    .line 61
    move-object v5, v0

    .line 62
    move v0, v8

    .line 63
    :goto_0
    sget-object v6, Lx1;->b:Lx1;

    .line 64
    .line 65
    if-ge v0, v1, :cond_3

    .line 66
    .line 67
    iput-object v3, p0, Lv2;->j:Ljava/lang/Object;

    .line 68
    .line 69
    iput-object p1, p0, Lv2;->e:Lv6;

    .line 70
    .line 71
    iput-object v5, p0, Lv2;->f:Lg3;

    .line 72
    .line 73
    iput-byte v1, p0, Lv2;->g:B

    .line 74
    .line 75
    iput v0, p0, Lv2;->h:I

    .line 76
    .line 77
    iput-byte v4, p0, Lv2;->i:B

    .line 78
    .line 79
    invoke-static {p0}, Lc3;->j(Ln8;)Ljava/lang/Object;

    .line 80
    .line 81
    .line 82
    move-result-object v7

    .line 83
    if-eq v7, v6, :cond_4

    .line 84
    .line 85
    :goto_1
    iget-object v6, p1, Lv6;->a:Le8;

    .line 86
    .line 87
    invoke-virtual {v6}, Le8;->c()Ljava/lang/Object;

    .line 88
    .line 89
    .line 90
    move-result-object v7

    .line 91
    check-cast v7, Ljava/lang/Number;

    .line 92
    .line 93
    invoke-virtual {v7}, Ljava/lang/Number;->intValue()I

    .line 94
    .line 95
    .line 96
    move-result v7

    .line 97
    add-int/2addr v7, v4

    .line 98
    invoke-static {v7}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 99
    .line 100
    .line 101
    move-result-object v7

    .line 102
    invoke-virtual {v6, v7}, Le8;->d(Ljava/lang/Object;)V

    .line 103
    .line 104
    .line 105
    add-int/2addr v0, v4

    .line 106
    goto :goto_0

    .line 107
    :cond_3
    iput-object v3, p0, Lv2;->j:Ljava/lang/Object;

    .line 108
    .line 109
    iput-object p1, p0, Lv2;->e:Lv6;

    .line 110
    .line 111
    iput-object v3, p0, Lv2;->f:Lg3;

    .line 112
    .line 113
    iput-byte v2, p0, Lv2;->i:B

    .line 114
    .line 115
    invoke-virtual {v5, p0}, Lg3;->W(Ln8;)Ljava/lang/Object;

    .line 116
    .line 117
    .line 118
    move-result-object p0

    .line 119
    if-ne p0, v6, :cond_5

    .line 120
    .line 121
    :cond_4
    return-object v6

    .line 122
    :cond_5
    move-object v8, p1

    .line 123
    move-object p1, p0

    .line 124
    move-object p0, v8

    .line 125
    :goto_2
    iget-object p0, p0, Lv6;->b:Lp2;

    .line 126
    .line 127
    iget-object p0, p0, Lp2;->c:Ljava/lang/Object;

    .line 128
    .line 129
    check-cast p0, Le8;

    .line 130
    .line 131
    invoke-virtual {p0}, Le8;->c()Ljava/lang/Object;

    .line 132
    .line 133
    .line 134
    move-result-object p0

    .line 135
    new-instance v0, Ljava/lang/StringBuilder;

    .line 136
    .line 137
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 138
    .line 139
    .line 140
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 141
    .line 142
    .line 143
    const-string p1, " "

    .line 144
    .line 145
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 146
    .line 147
    .line 148
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 149
    .line 150
    .line 151
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 152
    .line 153
    .line 154
    move-result-object p0

    .line 155
    return-object p0
.end method
