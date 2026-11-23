.class public final Lp2;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Li4;


# instance fields
.field public final synthetic b:B

.field public final c:Ljava/lang/Object;


# direct methods
.method public synthetic constructor <init>(Ljava/lang/Object;B)V
    .registers 3

    .line 1
    iput-byte p2, p0, Lp2;->b:B

    .line 2
    .line 3
    iput-object p1, p0, Lp2;->c:Ljava/lang/Object;

    .line 4
    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final b(Lj4;Lg1;)Ljava/lang/Object;
    .registers 14

    .line 1
    iget-byte v0, p0, Lp2;->b:B

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    const-string v2, "call to \'resume\' before \'invoke\' with coroutine"

    .line 5
    .line 6
    const/high16 v3, -0x80000000

    .line 7
    .line 8
    sget-object v4, Lc9;->a:Lc9;

    .line 9
    .line 10
    iget-object v5, p0, Lp2;->c:Ljava/lang/Object;

    .line 11
    .line 12
    sget-object v6, Lx1;->b:Lx1;

    .line 13
    .line 14
    const/4 v7, 0x1

    .line 15
    packed-switch v0, :pswitch_data_0

    .line 16
    .line 17
    .line 18
    instance-of v0, p2, Le;

    .line 19
    .line 20
    if-eqz v0, :cond_0

    .line 21
    .line 22
    move-object v0, p2

    .line 23
    check-cast v0, Le;

    .line 24
    .line 25
    iget v8, v0, Le;->h:I

    .line 26
    .line 27
    and-int v9, v8, v3

    .line 28
    .line 29
    if-eqz v9, :cond_0

    .line 30
    .line 31
    sub-int/2addr v8, v3

    .line 32
    iput v8, v0, Le;->h:I

    .line 33
    .line 34
    goto :goto_0

    .line 35
    :cond_0
    new-instance v0, Le;

    .line 36
    .line 37
    invoke-direct {v0, p0, p2}, Le;-><init>(Lp2;Lg1;)V

    .line 38
    .line 39
    .line 40
    :goto_0
    iget-object p0, v0, Le;->f:Ljava/lang/Object;

    .line 41
    .line 42
    iget p2, v0, Le;->h:I

    .line 43
    .line 44
    if-eqz p2, :cond_2

    .line 45
    .line 46
    if-ne p2, v7, :cond_1

    .line 47
    .line 48
    iget-object p1, v0, Le;->e:Lp7;

    .line 49
    .line 50
    :try_start_0
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 51
    .line 52
    .line 53
    goto :goto_1

    .line 54
    :catchall_0
    move-exception p0

    .line 55
    goto :goto_4

    .line 56
    :cond_1
    invoke-static {v2}, Lq;->a(Ljava/lang/String;)V

    .line 57
    .line 58
    .line 59
    goto :goto_2

    .line 60
    :cond_2
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 61
    .line 62
    .line 63
    new-instance p0, Lp7;

    .line 64
    .line 65
    iget-object p2, v0, Lg1;->c:Ll1;

    .line 66
    .line 67
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 68
    .line 69
    .line 70
    invoke-direct {p0, p1, p2}, Lp7;-><init>(Lj4;Ll1;)V

    .line 71
    .line 72
    .line 73
    :try_start_1
    iput-object p0, v0, Le;->e:Lp7;

    .line 74
    .line 75
    iput v7, v0, Le;->h:I

    .line 76
    .line 77
    check-cast v5, Lt2;

    .line 78
    .line 79
    invoke-virtual {v5, p0, v0}, Lt2;->c(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 80
    .line 81
    .line 82
    move-result-object p1
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 83
    if-eq p1, v6, :cond_3

    .line 84
    .line 85
    move-object p1, v4

    .line 86
    :cond_3
    if-ne p1, v6, :cond_4

    .line 87
    .line 88
    move-object v1, v6

    .line 89
    goto :goto_2

    .line 90
    :cond_4
    move-object p1, p0

    .line 91
    :goto_1
    invoke-virtual {p1}, Lg1;->i()V

    .line 92
    .line 93
    .line 94
    move-object v1, v4

    .line 95
    :goto_2
    return-object v1

    .line 96
    :goto_3
    move-object v10, p1

    .line 97
    move-object p1, p0

    .line 98
    move-object p0, v10

    .line 99
    goto :goto_4

    .line 100
    :catchall_1
    move-exception p1

    .line 101
    goto :goto_3

    .line 102
    :goto_4
    invoke-virtual {p1}, Lg1;->i()V

    .line 103
    .line 104
    .line 105
    throw p0

    .line 106
    :pswitch_0
    check-cast v5, Le8;

    .line 107
    .line 108
    invoke-virtual {v5, p1, p2}, Le8;->b(Lj4;Lg1;)Ljava/lang/Object;

    .line 109
    .line 110
    .line 111
    return-object v6

    .line 112
    :pswitch_1
    instance-of v0, p2, Ln2;

    .line 113
    .line 114
    if-eqz v0, :cond_5

    .line 115
    .line 116
    move-object v0, p2

    .line 117
    check-cast v0, Ln2;

    .line 118
    .line 119
    iget v8, v0, Ln2;->f:I

    .line 120
    .line 121
    and-int v9, v8, v3

    .line 122
    .line 123
    if-eqz v9, :cond_5

    .line 124
    .line 125
    sub-int/2addr v8, v3

    .line 126
    iput v8, v0, Ln2;->f:I

    .line 127
    .line 128
    goto :goto_5

    .line 129
    :cond_5
    new-instance v0, Ln2;

    .line 130
    .line 131
    invoke-direct {v0, p0, p2}, Ln2;-><init>(Lp2;Lg1;)V

    .line 132
    .line 133
    .line 134
    :goto_5
    iget-object p0, v0, Ln2;->e:Ljava/lang/Object;

    .line 135
    .line 136
    iget p2, v0, Ln2;->f:I

    .line 137
    .line 138
    if-eqz p2, :cond_7

    .line 139
    .line 140
    if-ne p2, v7, :cond_6

    .line 141
    .line 142
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 143
    .line 144
    .line 145
    goto :goto_6

    .line 146
    :cond_6
    invoke-static {v2}, Lq;->a(Ljava/lang/String;)V

    .line 147
    .line 148
    .line 149
    goto :goto_7

    .line 150
    :cond_7
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 151
    .line 152
    .line 153
    check-cast v5, Ll2;

    .line 154
    .line 155
    new-instance p0, Lk2;

    .line 156
    .line 157
    invoke-direct {p0, p1, v7}, Lk2;-><init>(Lj4;B)V

    .line 158
    .line 159
    .line 160
    iput v7, v0, Ln2;->f:I

    .line 161
    .line 162
    invoke-virtual {v5, p0, v0}, Ll2;->b(Lj4;Lg1;)Ljava/lang/Object;

    .line 163
    .line 164
    .line 165
    move-result-object p0

    .line 166
    if-ne p0, v6, :cond_8

    .line 167
    .line 168
    move-object v1, v6

    .line 169
    goto :goto_7

    .line 170
    :cond_8
    :goto_6
    move-object v1, v4

    .line 171
    :goto_7
    return-object v1

    .line 172
    nop

    .line 173
    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    iget-byte v0, p0, Lp2;->b:B

    .line 2
    .line 3
    packed-switch v0, :pswitch_data_0

    .line 4
    .line 5
    .line 6
    invoke-super {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 7
    .line 8
    .line 9
    move-result-object p0

    .line 10
    return-object p0

    .line 11
    :pswitch_0
    new-instance v0, Ljava/lang/StringBuilder;

    .line 12
    .line 13
    const-string v1, "<"

    .line 14
    .line 15
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 16
    .line 17
    .line 18
    iget-object p0, p0, Lp2;->c:Ljava/lang/Object;

    .line 19
    .line 20
    check-cast p0, Ljava/lang/String;

    .line 21
    .line 22
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 23
    .line 24
    .line 25
    const/16 p0, 0x3e

    .line 26
    .line 27
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 28
    .line 29
    .line 30
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 31
    .line 32
    .line 33
    move-result-object p0

    .line 34
    return-object p0

    .line 35
    :pswitch_data_0
    .packed-switch 0x3
        :pswitch_0
    .end packed-switch
.end method
