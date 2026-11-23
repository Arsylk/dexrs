.class public final Lfx/kotlin/coroutinesx/CoroutinesXKt;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000:\n\u0002\u0010\u0008\n\u0002\u0008\u0003\n\u0002\u0010!\n\u0002\u0010\u000e\n\u0002\u0008\u0008\n\u0002\u0018\u0002\n\u0002\u0008\u0005\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0018\u0002\n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0004\n\u0002\u0018\u0002\n\u0002\u0008\u0002\u001a\u0018\u0010\u0002\u001a\u00020\u00002\u0006\u0010\u0001\u001a\u00020\u0000H\u0086@\u00a2\u0006\u0004\u0008\u0002\u0010\u0003\u001a\u001e\u0010\u0007\u001a\u00020\u00002\u000c\u0010\u0006\u001a\u0008\u0012\u0004\u0012\u00020\u00050\u0004H\u0086@\u00a2\u0006\u0004\u0008\u0007\u0010\u0008\u001a\u0010\u0010\t\u001a\u00020\u0000H\u0086@\u00a2\u0006\u0004\u0008\t\u0010\n\u001a\u0018\u0010\u000c\u001a\u00020\u00052\u0006\u0010\u000b\u001a\u00020\u0000H\u0086@\u00a2\u0006\u0004\u0008\u000c\u0010\u0003\u001a\u001b\u0010\u000f\u001a\u0008\u0012\u0004\u0012\u00020\u00000\u000e2\u0006\u0010\r\u001a\u00020\u0000\u00a2\u0006\u0004\u0008\u000f\u0010\u0010\u001a\u0010\u0010\u0011\u001a\u00020\u0005H\u0086@\u00a2\u0006\u0004\u0008\u0011\u0010\n\u001a\u0010\u0010\u0012\u001a\u00020\u0005H\u0086@\u00a2\u0006\u0004\u0008\u0012\u0010\n\u001a\u0010\u0010\u0013\u001a\u00020\u0005H\u0086@\u00a2\u0006\u0004\u0008\u0013\u0010\n\u001a\u001c\u0010\u0015\u001a\u00020\u0000*\u00020\u00142\u0006\u0010\u000b\u001a\u00020\u0000H\u0086@\u00a2\u0006\u0004\u0008\u0015\u0010\u0016\u001a\u0010\u0010\u0017\u001a\u00020\u0005H\u0086@\u00a2\u0006\u0004\u0008\u0017\u0010\n\u001a\'\u0010\u001b\u001a\u00020\u001a*\u00020\u00182\u000c\u0010\u0006\u001a\u0008\u0012\u0004\u0012\u00020\u00050\u00042\u0006\u0010\u0019\u001a\u00020\u0005\u00a2\u0006\u0004\u0008\u001b\u0010\u001c\u001a\r\u0010\u001d\u001a\u00020\u0005\u00a2\u0006\u0004\u0008\u001d\u0010\u001e\u001a\r\u0010 \u001a\u00020\u001f\u00a2\u0006\u0004\u0008 \u0010!"
    }
    d2 = {
        "",
        "n",
        "countDown",
        "(ILf1;)Ljava/lang/Object;",
        "",
        "",
        "log",
        "launches",
        "(Ljava/util/List;Lf1;)Ljava/lang/Object;",
        "asyncs",
        "(Lf1;)Ljava/lang/Object;",
        "x",
        "switched",
        "limit",
        "Li4;",
        "numbers",
        "(I)Li4;",
        "flows",
        "stateFlows",
        "channels",
        "La8;",
        "await",
        "(La8;ILf1;)Ljava/lang/Object;",
        "timeouts",
        "Lw1;",
        "tag",
        "Lc6;",
        "spawn",
        "(Lw1;Ljava/util/List;Ljava/lang/String;)Lc6;",
        "useAll",
        "()Ljava/lang/String;",
        "Lc9;",
        "main",
        "()V"
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public static final asyncs(Lf1;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    new-instance v0, Ld2;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, v1}, Lg1;-><init>(Lf1;)V

    .line 5
    .line 6
    .line 7
    invoke-static {v0, p0}, Lc3;->b(Lg5;Lf1;)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    return-object p0
.end method

.method public static final await(La8;ILf1;)Ljava/lang/Object;
    .registers 5
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "La8;",
            "I",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    new-instance v0, Lz;

    .line 2
    .line 3
    invoke-static {p2}, Ly8;->g(Lf1;)Lf1;

    .line 4
    .line 5
    .line 6
    move-result-object p2

    .line 7
    const/4 v1, 0x1

    .line 8
    invoke-direct {v0, v1, p2}, Lz;-><init>(ILf1;)V

    .line 9
    .line 10
    .line 11
    invoke-virtual {v0}, Lz;->t()V

    .line 12
    .line 13
    .line 14
    new-instance p2, Lx;

    .line 15
    .line 16
    invoke-direct {p2}, Ljava/lang/Object;-><init>()V

    .line 17
    .line 18
    .line 19
    invoke-virtual {v0, p2}, Lz;->v(La7;)V

    .line 20
    .line 21
    .line 22
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 23
    .line 24
    .line 25
    add-int/lit8 p1, p1, 0x64

    .line 26
    .line 27
    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 28
    .line 29
    .line 30
    move-result-object p0

    .line 31
    invoke-virtual {v0, p0}, Lz;->j(Ljava/lang/Object;)V

    .line 32
    .line 33
    .line 34
    invoke-virtual {v0}, Lz;->s()Ljava/lang/Object;

    .line 35
    .line 36
    .line 37
    move-result-object p0

    .line 38
    return-object p0
.end method

.method public static final channels(Lf1;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    new-instance v0, Lg2;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, v1}, Lg1;-><init>(Lf1;)V

    .line 5
    .line 6
    .line 7
    invoke-static {v0, p0}, Lc3;->b(Lg5;Lf1;)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    return-object p0
.end method

.method public static final countDown(ILf1;)Ljava/lang/Object;
    .registers 7
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    instance-of v0, p1, Lh2;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p1

    .line 6
    check-cast v0, Lh2;

    .line 7
    .line 8
    iget v1, v0, Lh2;->i:I

    .line 9
    .line 10
    const/high16 v2, -0x80000000

    .line 11
    .line 12
    and-int v3, v1, v2

    .line 13
    .line 14
    if-eqz v3, :cond_0

    .line 15
    .line 16
    sub-int/2addr v1, v2

    .line 17
    iput v1, v0, Lh2;->i:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Lh2;

    .line 21
    .line 22
    invoke-direct {v0, p1}, Lg1;-><init>(Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p1, v0, Lh2;->h:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Lh2;->i:I

    .line 28
    .line 29
    const/4 v2, 0x1

    .line 30
    if-eqz v1, :cond_2

    .line 31
    .line 32
    if-ne v1, v2, :cond_1

    .line 33
    .line 34
    iget p0, v0, Lh2;->g:I

    .line 35
    .line 36
    iget v1, v0, Lh2;->f:I

    .line 37
    .line 38
    iget v3, v0, Lh2;->e:I

    .line 39
    .line 40
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 41
    .line 42
    .line 43
    move p1, v3

    .line 44
    goto :goto_2

    .line 45
    :cond_1
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 46
    .line 47
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 48
    .line 49
    .line 50
    const/4 p0, 0x0

    .line 51
    return-object p0

    .line 52
    :cond_2
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 53
    .line 54
    .line 55
    const/4 p1, 0x0

    .line 56
    move v1, p1

    .line 57
    move p1, p0

    .line 58
    :goto_1
    if-lez p0, :cond_4

    .line 59
    .line 60
    iput p1, v0, Lh2;->e:I

    .line 61
    .line 62
    iput v1, v0, Lh2;->f:I

    .line 63
    .line 64
    iput p0, v0, Lh2;->g:I

    .line 65
    .line 66
    iput v2, v0, Lh2;->i:I

    .line 67
    .line 68
    const-wide/16 v3, 0x1

    .line 69
    .line 70
    invoke-static {v3, v4, v0}, Ly8;->b(JLg1;)Ljava/lang/Object;

    .line 71
    .line 72
    .line 73
    move-result-object v3

    .line 74
    sget-object v4, Lx1;->b:Lx1;

    .line 75
    .line 76
    if-ne v3, v4, :cond_3

    .line 77
    .line 78
    return-object v4

    .line 79
    :cond_3
    :goto_2
    add-int/2addr v1, p0

    .line 80
    add-int/lit8 p0, p0, -0x1

    .line 81
    .line 82
    goto :goto_1

    .line 83
    :cond_4
    new-instance p0, Ljava/lang/Integer;

    .line 84
    .line 85
    invoke-direct {p0, v1}, Ljava/lang/Integer;-><init>(I)V

    .line 86
    .line 87
    .line 88
    return-object p0
.end method

.method public static final flows(Lf1;)Ljava/lang/Object;
    .registers 12
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    instance-of v0, p0, Lq2;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p0

    .line 6
    check-cast v0, Lq2;

    .line 7
    .line 8
    iget v1, v0, Lq2;->i:I

    .line 9
    .line 10
    const/high16 v2, -0x80000000

    .line 11
    .line 12
    and-int v3, v1, v2

    .line 13
    .line 14
    if-eqz v3, :cond_0

    .line 15
    .line 16
    sub-int/2addr v1, v2

    .line 17
    iput v1, v0, Lq2;->i:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Lq2;

    .line 21
    .line 22
    invoke-direct {v0, p0}, Lg1;-><init>(Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p0, v0, Lq2;->h:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Lq2;->i:I

    .line 28
    .line 29
    const/4 v2, 0x0

    .line 30
    const/4 v3, 0x1

    .line 31
    const/4 v4, 0x3

    .line 32
    const/4 v5, 0x2

    .line 33
    const/4 v6, 0x0

    .line 34
    sget-object v7, Lx1;->b:Lx1;

    .line 35
    .line 36
    if-eqz v1, :cond_4

    .line 37
    .line 38
    if-eq v1, v3, :cond_3

    .line 39
    .line 40
    if-eq v1, v5, :cond_2

    .line 41
    .line 42
    if-ne v1, v4, :cond_1

    .line 43
    .line 44
    iget v1, v0, Lq2;->g:I

    .line 45
    .line 46
    iget-object v0, v0, Lq2;->e:Ljava/util/List;

    .line 47
    .line 48
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 49
    .line 50
    .line 51
    goto/16 :goto_3

    .line 52
    .line 53
    :cond_1
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 54
    .line 55
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 56
    .line 57
    .line 58
    return-object v6

    .line 59
    :cond_2
    iget-object v1, v0, Lq2;->f:Lg7;

    .line 60
    .line 61
    iget-object v2, v0, Lq2;->e:Ljava/util/List;

    .line 62
    .line 63
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 64
    .line 65
    .line 66
    move-object p0, v2

    .line 67
    goto :goto_2

    .line 68
    :cond_3
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 69
    .line 70
    .line 71
    goto :goto_1

    .line 72
    :cond_4
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 73
    .line 74
    .line 75
    const/4 p0, 0x6

    .line 76
    invoke-static {p0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Li4;

    .line 77
    .line 78
    .line 79
    move-result-object p0

    .line 80
    new-instance v1, Ll2;

    .line 81
    .line 82
    invoke-direct {v1, p0, v2}, Ll2;-><init>(Li4;B)V

    .line 83
    .line 84
    .line 85
    new-instance p0, Lp2;

    .line 86
    .line 87
    invoke-direct {p0, v1, v2}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 88
    .line 89
    .line 90
    iput v3, v0, Lq2;->i:I

    .line 91
    .line 92
    new-instance v1, Ljava/util/ArrayList;

    .line 93
    .line 94
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V

    .line 95
    .line 96
    .line 97
    invoke-static {p0, v1, v0}, Ly8;->m(Lp2;Ljava/util/ArrayList;Lg1;)Ljava/lang/Object;

    .line 98
    .line 99
    .line 100
    move-result-object p0

    .line 101
    if-eq p0, v7, :cond_5

    .line 102
    .line 103
    :goto_1
    check-cast p0, Ljava/util/List;

    .line 104
    .line 105
    const/4 v1, 0x4

    .line 106
    invoke-static {v1}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Li4;

    .line 107
    .line 108
    .line 109
    move-result-object v1

    .line 110
    new-instance v8, Ljava/lang/Integer;

    .line 111
    .line 112
    invoke-direct {v8, v2}, Ljava/lang/Integer;-><init>(I)V

    .line 113
    .line 114
    .line 115
    new-instance v9, Lg7;

    .line 116
    .line 117
    invoke-direct {v9}, Ljava/lang/Object;-><init>()V

    .line 118
    .line 119
    .line 120
    iput-object v8, v9, Lg7;->b:Ljava/lang/Object;

    .line 121
    .line 122
    new-instance v8, Lm2;

    .line 123
    .line 124
    invoke-direct {v8, v9, v2}, Lm2;-><init>(Ljava/io/Serializable;B)V

    .line 125
    .line 126
    .line 127
    iput-object p0, v0, Lq2;->e:Ljava/util/List;

    .line 128
    .line 129
    iput-object v9, v0, Lq2;->f:Lg7;

    .line 130
    .line 131
    iput v5, v0, Lq2;->i:I

    .line 132
    .line 133
    invoke-interface {v1, v8, v0}, Li4;->b(Lj4;Lg1;)Ljava/lang/Object;

    .line 134
    .line 135
    .line 136
    move-result-object v1

    .line 137
    if-eq v1, v7, :cond_5

    .line 138
    .line 139
    move-object v1, v9

    .line 140
    :goto_2
    iget-object v1, v1, Lg7;->b:Ljava/lang/Object;

    .line 141
    .line 142
    check-cast v1, Ljava/lang/Number;

    .line 143
    .line 144
    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I

    .line 145
    .line 146
    .line 147
    move-result v1

    .line 148
    const/16 v2, 0x64

    .line 149
    .line 150
    invoke-static {v2}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->numbers(I)Li4;

    .line 151
    .line 152
    .line 153
    move-result-object v2

    .line 154
    new-instance v5, Ll2;

    .line 155
    .line 156
    invoke-direct {v5, v2, v3}, Ll2;-><init>(Li4;B)V

    .line 157
    .line 158
    .line 159
    new-instance v2, Lb2;

    .line 160
    .line 161
    invoke-direct {v2, v6, v3}, Lb2;-><init>(Lf1;B)V

    .line 162
    .line 163
    .line 164
    iput-object p0, v0, Lq2;->e:Ljava/util/List;

    .line 165
    .line 166
    iput-object v6, v0, Lq2;->f:Lg7;

    .line 167
    .line 168
    iput v1, v0, Lq2;->g:I

    .line 169
    .line 170
    iput v4, v0, Lq2;->i:I

    .line 171
    .line 172
    invoke-static {v5, v2, v0}, Lc3;->c(Li4;Lg5;Lg1;)Ljava/lang/Object;

    .line 173
    .line 174
    .line 175
    move-result-object v0

    .line 176
    if-ne v0, v7, :cond_6

    .line 177
    .line 178
    :cond_5
    return-object v7

    .line 179
    :cond_6
    move-object v10, v0

    .line 180
    move-object v0, p0

    .line 181
    move-object p0, v10

    .line 182
    :goto_3
    check-cast p0, Ljava/lang/Number;

    .line 183
    .line 184
    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    .line 185
    .line 186
    .line 187
    move-result p0

    .line 188
    new-instance v2, Ljava/lang/StringBuilder;

    .line 189
    .line 190
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    .line 191
    .line 192
    .line 193
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 194
    .line 195
    .line 196
    const-string v0, " "

    .line 197
    .line 198
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 199
    .line 200
    .line 201
    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 202
    .line 203
    .line 204
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 205
    .line 206
    .line 207
    invoke-virtual {v2, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 208
    .line 209
    .line 210
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 211
    .line 212
    .line 213
    move-result-object p0

    .line 214
    return-object p0
.end method

.method public static final launches(Ljava/util/List;Lf1;)Ljava/lang/Object;
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    new-instance v0, Ls2;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, p0, v1}, Ls2;-><init>(Ljava/util/List;Lf1;)V

    .line 5
    .line 6
    .line 7
    invoke-static {v0, p1}, Lc3;->b(Lg5;Lf1;)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    return-object p0
.end method

.method public static final main()V
    .registers 2

    .line 1
    invoke-static {}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->useAll()Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object v0

    .line 5
    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    .line 6
    .line 7
    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 8
    .line 9
    .line 10
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    .line 11
    invoke-static {}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->main()V

    return-void
.end method

.method public static final numbers(I)Li4;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I)",
            "Li4;"
        }
    .end annotation

    .line 1
    new-instance v0, Lt2;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, p0, v1}, Lt2;-><init>(ILf1;)V

    .line 5
    .line 6
    .line 7
    new-instance p0, Lp2;

    .line 8
    .line 9
    const/4 v1, 0x2

    .line 10
    invoke-direct {p0, v0, v1}, Lp2;-><init>(Ljava/lang/Object;B)V

    .line 11
    .line 12
    .line 13
    return-object p0
.end method

.method public static final spawn(Lw1;Ljava/util/List;Ljava/lang/String;)Lc6;
    .registers 5
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lw1;",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;",
            "Ljava/lang/String;",
            ")",
            "Lc6;"
        }
    .end annotation

    .line 1
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 5
    .line 6
    .line 7
    invoke-virtual {p2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 8
    .line 9
    .line 10
    new-instance v0, Lu2;

    .line 11
    .line 12
    const/4 v1, 0x0

    .line 13
    invoke-direct {v0, p1, p2, v1}, Lu2;-><init>(Ljava/util/List;Ljava/lang/String;Lf1;)V

    .line 14
    .line 15
    .line 16
    const/4 p1, 0x3

    .line 17
    invoke-static {p0, v1, v0, p1}, Lw5;->f(Lw1;Ls1;Lg5;I)Lc8;

    .line 18
    .line 19
    .line 20
    move-result-object p0

    .line 21
    return-object p0
.end method

.method public static final stateFlows(Lf1;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    new-instance v0, Lv2;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, v1}, Lg1;-><init>(Lf1;)V

    .line 5
    .line 6
    .line 7
    invoke-static {v0, p0}, Lc3;->b(Lg5;Lf1;)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    return-object p0
.end method

.method public static final switched(ILf1;)Ljava/lang/Object;
    .registers 9
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(I",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    instance-of v0, p1, Lw2;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p1

    .line 6
    check-cast v0, Lw2;

    .line 7
    .line 8
    iget v1, v0, Lw2;->h:I

    .line 9
    .line 10
    const/high16 v2, -0x80000000

    .line 11
    .line 12
    and-int v3, v1, v2

    .line 13
    .line 14
    if-eqz v3, :cond_0

    .line 15
    .line 16
    sub-int/2addr v1, v2

    .line 17
    iput v1, v0, Lw2;->h:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Lw2;

    .line 21
    .line 22
    invoke-direct {v0, p1}, Lg1;-><init>(Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p1, v0, Lw2;->g:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Lw2;->h:I

    .line 28
    .line 29
    const/4 v2, 0x0

    .line 30
    const/4 v3, 0x1

    .line 31
    const/4 v4, 0x2

    .line 32
    sget-object v5, Lx1;->b:Lx1;

    .line 33
    .line 34
    if-eqz v1, :cond_3

    .line 35
    .line 36
    if-eq v1, v3, :cond_2

    .line 37
    .line 38
    if-ne v1, v4, :cond_1

    .line 39
    .line 40
    iget p0, v0, Lw2;->f:I

    .line 41
    .line 42
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 43
    .line 44
    .line 45
    goto :goto_2

    .line 46
    :cond_1
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 47
    .line 48
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 49
    .line 50
    .line 51
    return-object v2

    .line 52
    :cond_2
    iget p0, v0, Lw2;->e:I

    .line 53
    .line 54
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 55
    .line 56
    .line 57
    goto :goto_1

    .line 58
    :cond_3
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 59
    .line 60
    .line 61
    sget-object p1, Ln3;->a:Lf3;

    .line 62
    .line 63
    new-instance v1, Lb2;

    .line 64
    .line 65
    invoke-direct {v1, p0, v2, v4}, Lb2;-><init>(ILf1;B)V

    .line 66
    .line 67
    .line 68
    iput p0, v0, Lw2;->e:I

    .line 69
    .line 70
    iput v3, v0, Lw2;->h:I

    .line 71
    .line 72
    invoke-static {p1, v1, v0}, Lw5;->r(Ld;Lg5;Lw2;)Ljava/lang/Object;

    .line 73
    .line 74
    .line 75
    move-result-object p1

    .line 76
    if-eq p1, v5, :cond_4

    .line 77
    .line 78
    :goto_1
    check-cast p1, Ljava/lang/Number;

    .line 79
    .line 80
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 81
    .line 82
    .line 83
    move-result p1

    .line 84
    new-instance v1, Ls1;

    .line 85
    .line 86
    const-string v3, "named"

    .line 87
    .line 88
    invoke-direct {v1, v3}, Ls1;-><init>(Ljava/lang/String;)V

    .line 89
    .line 90
    .line 91
    new-instance v3, Lx2;

    .line 92
    .line 93
    invoke-direct {v3, v2}, Lg1;-><init>(Lf1;)V

    .line 94
    .line 95
    .line 96
    iput p0, v0, Lw2;->e:I

    .line 97
    .line 98
    iput p1, v0, Lw2;->f:I

    .line 99
    .line 100
    iput v4, v0, Lw2;->h:I

    .line 101
    .line 102
    invoke-static {v1, v3, v0}, Lw5;->r(Ld;Lg5;Lw2;)Ljava/lang/Object;

    .line 103
    .line 104
    .line 105
    move-result-object p0

    .line 106
    if-ne p0, v5, :cond_5

    .line 107
    .line 108
    :cond_4
    return-object v5

    .line 109
    :cond_5
    move v6, p1

    .line 110
    move-object p1, p0

    .line 111
    move p0, v6

    .line 112
    :goto_2
    check-cast p1, Ljava/lang/String;

    .line 113
    .line 114
    new-instance v0, Ljava/lang/StringBuilder;

    .line 115
    .line 116
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 117
    .line 118
    .line 119
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 120
    .line 121
    .line 122
    const-string p0, " "

    .line 123
    .line 124
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 125
    .line 126
    .line 127
    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 128
    .line 129
    .line 130
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 131
    .line 132
    .line 133
    move-result-object p0

    .line 134
    return-object p0
.end method

.method public static final timeouts(Lf1;)Ljava/lang/Object;
    .registers 10
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Lf1;",
            ")",
            "Ljava/lang/Object;"
        }
    .end annotation

    .line 1
    instance-of v0, p0, Ly2;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    move-object v0, p0

    .line 6
    check-cast v0, Ly2;

    .line 7
    .line 8
    iget v1, v0, Ly2;->g:I

    .line 9
    .line 10
    const/high16 v2, -0x80000000

    .line 11
    .line 12
    and-int v3, v1, v2

    .line 13
    .line 14
    if-eqz v3, :cond_0

    .line 15
    .line 16
    sub-int/2addr v1, v2

    .line 17
    iput v1, v0, Ly2;->g:I

    .line 18
    .line 19
    goto :goto_0

    .line 20
    :cond_0
    new-instance v0, Ly2;

    .line 21
    .line 22
    invoke-direct {v0, p0}, Lg1;-><init>(Lf1;)V

    .line 23
    .line 24
    .line 25
    :goto_0
    iget-object p0, v0, Ly2;->f:Ljava/lang/Object;

    .line 26
    .line 27
    iget v1, v0, Ly2;->g:I

    .line 28
    .line 29
    const/4 v2, 0x0

    .line 30
    const/4 v3, 0x1

    .line 31
    const/4 v4, 0x2

    .line 32
    sget-object v5, Lx1;->b:Lx1;

    .line 33
    .line 34
    if-eqz v1, :cond_3

    .line 35
    .line 36
    if-eq v1, v3, :cond_2

    .line 37
    .line 38
    if-ne v1, v4, :cond_1

    .line 39
    .line 40
    iget-object v0, v0, Ly2;->e:Ljava/lang/String;

    .line 41
    .line 42
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 43
    .line 44
    .line 45
    goto :goto_2

    .line 46
    :cond_1
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 47
    .line 48
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 49
    .line 50
    .line 51
    return-object v2

    .line 52
    :cond_2
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 53
    .line 54
    .line 55
    goto :goto_1

    .line 56
    :cond_3
    invoke-static {p0}, Lw5;->o(Ljava/lang/Object;)V

    .line 57
    .line 58
    .line 59
    new-instance p0, Lc2;

    .line 60
    .line 61
    invoke-direct {p0, v2, v3}, Lc2;-><init>(Lf1;B)V

    .line 62
    .line 63
    .line 64
    iput v3, v0, Ly2;->g:I

    .line 65
    .line 66
    const-wide/16 v6, 0x3e8

    .line 67
    .line 68
    invoke-static {v6, v7, p0, v0}, Ly8;->p(JLg5;Lg1;)Ljava/lang/Object;

    .line 69
    .line 70
    .line 71
    move-result-object p0

    .line 72
    if-eq p0, v5, :cond_4

    .line 73
    .line 74
    :goto_1
    check-cast p0, Ljava/lang/String;

    .line 75
    .line 76
    new-instance v1, Lc2;

    .line 77
    .line 78
    invoke-direct {v1, v2, v4}, Lc2;-><init>(Lf1;B)V

    .line 79
    .line 80
    .line 81
    iput-object p0, v0, Ly2;->e:Ljava/lang/String;

    .line 82
    .line 83
    iput v4, v0, Ly2;->g:I

    .line 84
    .line 85
    const-wide/16 v2, 0x5

    .line 86
    .line 87
    invoke-static {v2, v3, v1, v0}, Ly8;->p(JLg5;Lg1;)Ljava/lang/Object;

    .line 88
    .line 89
    .line 90
    move-result-object v0

    .line 91
    if-ne v0, v5, :cond_5

    .line 92
    .line 93
    :cond_4
    return-object v5

    .line 94
    :cond_5
    move-object v8, v0

    .line 95
    move-object v0, p0

    .line 96
    move-object p0, v8

    .line 97
    :goto_2
    check-cast p0, Ljava/lang/String;

    .line 98
    .line 99
    new-instance v1, Ljava/lang/StringBuilder;

    .line 100
    .line 101
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 102
    .line 103
    .line 104
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 105
    .line 106
    .line 107
    const-string v0, " "

    .line 108
    .line 109
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 110
    .line 111
    .line 112
    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 113
    .line 114
    .line 115
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 116
    .line 117
    .line 118
    move-result-object p0

    .line 119
    return-object p0
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 9

    .line 1
    new-instance v0, Lz2;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    invoke-direct {v0, v1}, Lg1;-><init>(Lf1;)V

    .line 5
    .line 6
    .line 7
    invoke-static {}, Ljava/lang/Thread;->currentThread()Ljava/lang/Thread;

    .line 8
    .line 9
    .line 10
    move-result-object v2

    .line 11
    sget-object v3, Lh1;->b:Lh1;

    .line 12
    .line 13
    invoke-static {}, Ls8;->a()Lx3;

    .line 14
    .line 15
    .line 16
    move-result-object v4

    .line 17
    sget-object v5, Lt3;->b:Lt3;

    .line 18
    .line 19
    const/4 v6, 0x1

    .line 20
    invoke-static {v5, v4, v6}, Lw5;->d(Ll1;Ll1;Z)Ll1;

    .line 21
    .line 22
    .line 23
    move-result-object v5

    .line 24
    sget-boolean v6, La3;->a:Z

    .line 25
    .line 26
    if-eqz v6, :cond_0

    .line 27
    .line 28
    new-instance v6, Lr1;

    .line 29
    .line 30
    sget-object v7, La3;->c:Ljava/util/concurrent/atomic/AtomicLong;

    .line 31
    .line 32
    invoke-virtual {v7}, Ljava/util/concurrent/atomic/AtomicLong;->incrementAndGet()J

    .line 33
    .line 34
    .line 35
    move-result-wide v7

    .line 36
    invoke-direct {v6, v7, v8}, Lr1;-><init>(J)V

    .line 37
    .line 38
    .line 39
    invoke-interface {v5, v6}, Ll1;->n(Ll1;)Ll1;

    .line 40
    .line 41
    .line 42
    move-result-object v6

    .line 43
    goto :goto_0

    .line 44
    :cond_0
    move-object v6, v5

    .line 45
    :goto_0
    sget-object v7, Ln3;->a:Lf3;

    .line 46
    .line 47
    if-eq v5, v7, :cond_1

    .line 48
    .line 49
    invoke-interface {v5, v3}, Ll1;->b(Lk1;)Lj1;

    .line 50
    .line 51
    .line 52
    move-result-object v3

    .line 53
    if-nez v3, :cond_1

    .line 54
    .line 55
    invoke-interface {v6, v7}, Ll1;->n(Ll1;)Ll1;

    .line 56
    .line 57
    .line 58
    move-result-object v6

    .line 59
    :cond_1
    new-instance v3, Ln;

    .line 60
    .line 61
    invoke-direct {v3, v6, v2, v4}, Ln;-><init>(Ll1;Ljava/lang/Thread;Lx3;)V

    .line 62
    .line 63
    .line 64
    sget-object v2, Lz1;->b:Lz1;

    .line 65
    .line 66
    invoke-virtual {v3, v2, v3, v0}, Lc;->V(Lz1;Lc;Lg5;)V

    .line 67
    .line 68
    .line 69
    const/4 v0, 0x0

    .line 70
    iget-object v2, v3, Ln;->f:Lx3;

    .line 71
    .line 72
    if-eqz v2, :cond_2

    .line 73
    .line 74
    sget v4, Lx3;->g:I

    .line 75
    .line 76
    invoke-virtual {v2, v0}, Lx3;->q(Z)V

    .line 77
    .line 78
    .line 79
    :cond_2
    :goto_1
    if-eqz v2, :cond_3

    .line 80
    .line 81
    :try_start_0
    invoke-virtual {v2}, Lx3;->r()J

    .line 82
    .line 83
    .line 84
    move-result-wide v4

    .line 85
    goto :goto_2

    .line 86
    :cond_3
    const-wide v4, 0x7fffffffffffffffL

    .line 87
    .line 88
    .line 89
    .line 90
    .line 91
    :goto_2
    invoke-virtual {v3}, Lj6;->C()Ljava/lang/Object;

    .line 92
    .line 93
    .line 94
    move-result-object v6

    .line 95
    instance-of v6, v6, Ls5;

    .line 96
    .line 97
    if-eqz v6, :cond_4

    .line 98
    .line 99
    invoke-static {v3, v4, v5}, Ljava/util/concurrent/locks/LockSupport;->parkNanos(Ljava/lang/Object;J)V

    .line 100
    .line 101
    .line 102
    invoke-static {}, Ljava/lang/Thread;->interrupted()Z

    .line 103
    .line 104
    .line 105
    move-result v4

    .line 106
    if-eqz v4, :cond_2

    .line 107
    .line 108
    new-instance v4, Ljava/lang/InterruptedException;

    .line 109
    .line 110
    invoke-direct {v4}, Ljava/lang/InterruptedException;-><init>()V

    .line 111
    .line 112
    .line 113
    invoke-virtual {v3, v4}, Lj6;->u(Ljava/lang/Object;)Z
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 114
    .line 115
    .line 116
    goto :goto_1

    .line 117
    :cond_4
    if-eqz v2, :cond_5

    .line 118
    .line 119
    sget v4, Lx3;->g:I

    .line 120
    .line 121
    invoke-virtual {v2, v0}, Lx3;->o(Z)V

    .line 122
    .line 123
    .line 124
    :cond_5
    invoke-virtual {v3}, Lj6;->C()Ljava/lang/Object;

    .line 125
    .line 126
    .line 127
    move-result-object v0

    .line 128
    invoke-static {v0}, Ly8;->n(Ljava/lang/Object;)Ljava/lang/Object;

    .line 129
    .line 130
    .line 131
    move-result-object v0

    .line 132
    instance-of v2, v0, La1;

    .line 133
    .line 134
    if-eqz v2, :cond_6

    .line 135
    .line 136
    move-object v1, v0

    .line 137
    check-cast v1, La1;

    .line 138
    .line 139
    :cond_6
    if-nez v1, :cond_7

    .line 140
    .line 141
    check-cast v0, Ljava/lang/String;

    .line 142
    .line 143
    return-object v0

    .line 144
    :cond_7
    iget-object v0, v1, La1;->a:Ljava/lang/Throwable;

    .line 145
    .line 146
    throw v0

    .line 147
    :catchall_0
    move-exception v1

    .line 148
    if-eqz v2, :cond_8

    .line 149
    .line 150
    sget v3, Lx3;->g:I

    .line 151
    .line 152
    invoke-virtual {v2, v0}, Lx3;->o(Z)V

    .line 153
    .line 154
    .line 155
    :cond_8
    throw v1
.end method
