.class public final Ld2;
.super Ln8;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lg5;


# instance fields
.field public e:Ljava/util/ArrayList;

.field public f:I

.field public g:B

.field public synthetic h:Ljava/lang/Object;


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
    invoke-virtual {p0, p2, p1}, Ld2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p0, Ld2;

    .line 10
    .line 11
    sget-object p1, Lc9;->a:Lc9;

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Ld2;->h(Ljava/lang/Object;)Ljava/lang/Object;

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
    new-instance p0, Ld2;

    .line 2
    .line 3
    invoke-direct {p0, p1}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    iput-object p2, p0, Ld2;->h:Ljava/lang/Object;

    .line 7
    .line 8
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 15

    .line 1
    iget-object v0, p0, Ld2;->h:Ljava/lang/Object;

    .line 2
    .line 3
    check-cast v0, Lw1;

    .line 4
    .line 5
    iget-byte v1, p0, Ld2;->g:B

    .line 6
    .line 7
    const/4 v2, 0x0

    .line 8
    const/4 v3, 0x2

    .line 9
    const/4 v4, 0x1

    .line 10
    const/4 v5, 0x0

    .line 11
    sget-object v6, Lx1;->b:Lx1;

    .line 12
    .line 13
    if-eqz v1, :cond_2

    .line 14
    .line 15
    if-eq v1, v4, :cond_1

    .line 16
    .line 17
    if-ne v1, v3, :cond_0

    .line 18
    .line 19
    iget p0, p0, Ld2;->f:I

    .line 20
    .line 21
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 22
    .line 23
    .line 24
    goto/16 :goto_7

    .line 25
    .line 26
    :cond_0
    const-string p0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 27
    .line 28
    invoke-static {p0}, Lq;->a(Ljava/lang/String;)V

    .line 29
    .line 30
    .line 31
    return-object v5

    .line 32
    :cond_1
    iget-object v0, p0, Ld2;->e:Ljava/util/ArrayList;

    .line 33
    .line 34
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 35
    .line 36
    .line 37
    goto :goto_2

    .line 38
    :cond_2
    invoke-static {p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 39
    .line 40
    .line 41
    new-instance p1, Lc2;

    .line 42
    .line 43
    invoke-direct {p1, v5, v2}, Lc2;-><init>(Lf1;B)V

    .line 44
    .line 45
    .line 46
    invoke-static {v0, p1}, Lw5;->b(Lw1;Lg5;)Lg3;

    .line 47
    .line 48
    .line 49
    move-result-object p1

    .line 50
    new-instance v1, Lv5;

    .line 51
    .line 52
    const/4 v7, 0x4

    .line 53
    invoke-direct {v1, v3, v7, v4}, Lv5;-><init>(III)V

    .line 54
    .line 55
    .line 56
    new-instance v7, Ljava/util/ArrayList;

    .line 57
    .line 58
    invoke-static {v1}, Lr0;->s(Ljava/lang/Iterable;)I

    .line 59
    .line 60
    .line 61
    move-result v8

    .line 62
    invoke-direct {v7, v8}, Ljava/util/ArrayList;-><init>(I)V

    .line 63
    .line 64
    .line 65
    invoke-virtual {v1}, Lv5;->iterator()Ljava/util/Iterator;

    .line 66
    .line 67
    .line 68
    move-result-object v1

    .line 69
    :goto_0
    move-object v8, v1

    .line 70
    check-cast v8, Lu5;

    .line 71
    .line 72
    iget-boolean v9, v8, Lu5;->c:Z

    .line 73
    .line 74
    if-eqz v9, :cond_5

    .line 75
    .line 76
    iget v10, v8, Lu5;->d:I

    .line 77
    .line 78
    iget v11, v8, Lu5;->b:I

    .line 79
    .line 80
    if-ne v10, v11, :cond_4

    .line 81
    .line 82
    if-eqz v9, :cond_3

    .line 83
    .line 84
    iput-boolean v2, v8, Lu5;->c:Z

    .line 85
    .line 86
    goto :goto_1

    .line 87
    :cond_3
    new-instance p0, Ljava/util/NoSuchElementException;

    .line 88
    .line 89
    invoke-direct {p0}, Ljava/util/NoSuchElementException;-><init>()V

    .line 90
    .line 91
    .line 92
    throw p0

    .line 93
    :cond_4
    iget v9, v8, Lu5;->a:I

    .line 94
    .line 95
    add-int/2addr v9, v10

    .line 96
    iput v9, v8, Lu5;->d:I

    .line 97
    .line 98
    :goto_1
    new-instance v8, Lb2;

    .line 99
    .line 100
    invoke-direct {v8, v10, v5, v2}, Lb2;-><init>(ILf1;B)V

    .line 101
    .line 102
    .line 103
    invoke-static {v0, v8}, Lw5;->b(Lw1;Lg5;)Lg3;

    .line 104
    .line 105
    .line 106
    move-result-object v8

    .line 107
    invoke-virtual {v7, v8}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 108
    .line 109
    .line 110
    goto :goto_0

    .line 111
    :cond_5
    iput-object v5, p0, Ld2;->h:Ljava/lang/Object;

    .line 112
    .line 113
    iput-object v7, p0, Ld2;->e:Ljava/util/ArrayList;

    .line 114
    .line 115
    iput-byte v4, p0, Ld2;->g:B

    .line 116
    .line 117
    invoke-virtual {p1, p0}, Lg3;->W(Ln8;)Ljava/lang/Object;

    .line 118
    .line 119
    .line 120
    move-result-object p1

    .line 121
    if-eq p1, v6, :cond_a

    .line 122
    .line 123
    move-object v0, v7

    .line 124
    :goto_2
    check-cast p1, Ljava/lang/Number;

    .line 125
    .line 126
    invoke-virtual {p1}, Ljava/lang/Number;->intValue()I

    .line 127
    .line 128
    .line 129
    move-result p1

    .line 130
    iput-object v5, p0, Ld2;->h:Ljava/lang/Object;

    .line 131
    .line 132
    iput-object v5, p0, Ld2;->e:Ljava/util/ArrayList;

    .line 133
    .line 134
    iput p1, p0, Ld2;->f:I

    .line 135
    .line 136
    iput-byte v3, p0, Ld2;->g:B

    .line 137
    .line 138
    invoke-interface {v0}, Ljava/util/Collection;->isEmpty()Z

    .line 139
    .line 140
    .line 141
    move-result v1

    .line 142
    if-eqz v1, :cond_6

    .line 143
    .line 144
    sget-object p0, Lv3;->b:Lv3;

    .line 145
    .line 146
    goto :goto_6

    .line 147
    :cond_6
    new-instance v1, Ll;

    .line 148
    .line 149
    new-array v3, v2, [Lg3;

    .line 150
    .line 151
    invoke-interface {v0, v3}, Ljava/util/Collection;->toArray([Ljava/lang/Object;)[Ljava/lang/Object;

    .line 152
    .line 153
    .line 154
    move-result-object v0

    .line 155
    check-cast v0, [Lg3;

    .line 156
    .line 157
    invoke-direct {v1, v0}, Ll;-><init>([Lg3;)V

    .line 158
    .line 159
    .line 160
    new-instance v3, Lz;

    .line 161
    .line 162
    invoke-static {p0}, Ly8;->g(Lf1;)Lf1;

    .line 163
    .line 164
    .line 165
    move-result-object p0

    .line 166
    invoke-direct {v3, v4, p0}, Lz;-><init>(ILf1;)V

    .line 167
    .line 168
    .line 169
    invoke-virtual {v3}, Lz;->t()V

    .line 170
    .line 171
    .line 172
    array-length p0, v0

    .line 173
    new-array v5, p0, [Lj;

    .line 174
    .line 175
    move v7, v2

    .line 176
    :goto_3
    if-ge v7, p0, :cond_7

    .line 177
    .line 178
    aget-object v8, v0, v7

    .line 179
    .line 180
    invoke-virtual {v8}, Lj6;->start()Z

    .line 181
    .line 182
    .line 183
    new-instance v9, Lj;

    .line 184
    .line 185
    invoke-direct {v9, v1, v3}, Lj;-><init>(Ll;Lz;)V

    .line 186
    .line 187
    .line 188
    invoke-static {v8, v4, v9}, Ly7;->g(Lc6;ZLf6;)Lo3;

    .line 189
    .line 190
    .line 191
    move-result-object v8

    .line 192
    iput-object v8, v9, Lj;->g:Lo3;

    .line 193
    .line 194
    aput-object v9, v5, v7

    .line 195
    .line 196
    add-int/lit8 v7, v7, 0x1

    .line 197
    .line 198
    goto :goto_3

    .line 199
    :cond_7
    new-instance v0, Lk;

    .line 200
    .line 201
    invoke-direct {v0, v5}, Lk;-><init>([Lj;)V

    .line 202
    .line 203
    .line 204
    move v1, v2

    .line 205
    :goto_4
    if-ge v1, p0, :cond_8

    .line 206
    .line 207
    aget-object v4, v5, v1

    .line 208
    .line 209
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 210
    .line 211
    .line 212
    sget-object v7, Li;->a:Lsun/misc/Unsafe;

    .line 213
    .line 214
    sget-wide v8, Lj;->i:J

    .line 215
    .line 216
    invoke-virtual {v7, v4, v8, v9, v0}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 217
    .line 218
    .line 219
    add-int/lit8 v1, v1, 0x1

    .line 220
    .line 221
    goto :goto_4

    .line 222
    :cond_8
    sget-object p0, Li;->a:Lsun/misc/Unsafe;

    .line 223
    .line 224
    sget-wide v4, Lz;->h:J

    .line 225
    .line 226
    invoke-virtual {p0, v3, v4, v5}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 227
    .line 228
    .line 229
    move-result-object p0

    .line 230
    instance-of p0, p0, La7;

    .line 231
    .line 232
    if-nez p0, :cond_9

    .line 233
    .line 234
    invoke-virtual {v0}, Lk;->b()V

    .line 235
    .line 236
    .line 237
    goto :goto_5

    .line 238
    :cond_9
    invoke-virtual {v3, v0}, Lz;->v(La7;)V

    .line 239
    .line 240
    .line 241
    :goto_5
    invoke-virtual {v3}, Lz;->s()Ljava/lang/Object;

    .line 242
    .line 243
    .line 244
    move-result-object p0

    .line 245
    :goto_6
    if-ne p0, v6, :cond_b

    .line 246
    .line 247
    :cond_a
    return-object v6

    .line 248
    :cond_b
    move v12, p1

    .line 249
    move-object p1, p0

    .line 250
    move p0, v12

    .line 251
    :goto_7
    check-cast p1, Ljava/lang/Iterable;

    .line 252
    .line 253
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 254
    .line 255
    .line 256
    invoke-interface {p1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    .line 257
    .line 258
    .line 259
    move-result-object p1

    .line 260
    :goto_8
    invoke-interface {p1}, Ljava/util/Iterator;->hasNext()Z

    .line 261
    .line 262
    .line 263
    move-result v0

    .line 264
    if-eqz v0, :cond_c

    .line 265
    .line 266
    invoke-interface {p1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 267
    .line 268
    .line 269
    move-result-object v0

    .line 270
    check-cast v0, Ljava/lang/Number;

    .line 271
    .line 272
    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    .line 273
    .line 274
    .line 275
    move-result v0

    .line 276
    add-int/2addr v2, v0

    .line 277
    goto :goto_8

    .line 278
    :cond_c
    add-int/2addr p0, v2

    .line 279
    new-instance p1, Ljava/lang/Integer;

    .line 280
    .line 281
    invoke-direct {p1, p0}, Ljava/lang/Integer;-><init>(I)V

    .line 282
    .line 283
    .line 284
    return-object p1
.end method
