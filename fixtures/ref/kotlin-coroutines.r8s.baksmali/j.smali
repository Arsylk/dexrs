.class public final Lj;
.super Lo0;
.source "r8-map-id-bd124a52170b8373e333c5ede22920dece4d8c45310e9dccf9d167b4d923498f"

# interfaces
.implements Lc0;


# instance fields
.field public b:I

.field public c:I

.field public d:I

.field public e:B

.field public synthetic f:Lt0;

.field public final synthetic g:I


# direct methods
.method public constructor <init>(ILc;)V
    .registers 3

    .line 1
    iput p1, p0, Lj;->g:I

    .line 2
    .line 3
    invoke-direct {p0, p2}, Ln0;-><init>(Lc;)V

    .line 4
    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final d(Ljava/lang/Object;La;)Ljava/lang/Object;
    .registers 3

    .line 1
    check-cast p1, Lt0;

    .line 2
    .line 3
    invoke-virtual {p0, p1, p2}, Lj;->g(Ljava/lang/Object;Lc;)Lc;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    check-cast p0, Lj;

    .line 8
    .line 9
    sget-object p1, La1;->a:La1;

    .line 10
    .line 11
    invoke-virtual {p0, p1}, Lj;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 12
    .line 13
    .line 14
    move-result-object p0

    .line 15
    return-object p0
.end method

.method public final g(Ljava/lang/Object;Lc;)Lc;
    .registers 4

    .line 1
    new-instance v0, Lj;

    .line 2
    .line 3
    iget p0, p0, Lj;->g:I

    .line 4
    .line 5
    invoke-direct {v0, p0, p2}, Lj;-><init>(ILc;)V

    .line 6
    .line 7
    .line 8
    check-cast p1, Lt0;

    .line 9
    .line 10
    iput-object p1, v0, Lj;->f:Lt0;

    .line 11
    .line 12
    return-object v0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 14

    .line 1
    iget-object v0, p0, Lj;->f:Lt0;

    .line 2
    .line 3
    iget-byte v1, p0, Lj;->e:B

    .line 4
    .line 5
    const/high16 v2, -0x80000000

    .line 6
    .line 7
    sget-object v3, La1;->a:La1;

    .line 8
    .line 9
    iget v4, p0, Lj;->g:I

    .line 10
    .line 11
    const/4 v5, 0x0

    .line 12
    const/4 v6, 0x3

    .line 13
    const/4 v7, 0x2

    .line 14
    const/4 v8, 0x1

    .line 15
    sget-object v9, Le;->a:Le;

    .line 16
    .line 17
    if-eqz v1, :cond_3

    .line 18
    .line 19
    if-eq v1, v8, :cond_2

    .line 20
    .line 21
    if-eq v1, v7, :cond_1

    .line 22
    .line 23
    if-ne v1, v6, :cond_0

    .line 24
    .line 25
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 26
    .line 27
    .line 28
    return-object v3

    .line 29
    :cond_0
    new-instance p0, Ljava/lang/IllegalStateException;

    .line 30
    .line 31
    const-string p1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 32
    .line 33
    invoke-direct {p0, p1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 34
    .line 35
    .line 36
    throw p0

    .line 37
    :cond_1
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 38
    .line 39
    .line 40
    goto/16 :goto_8

    .line 41
    .line 42
    :cond_2
    iget v1, p0, Lj;->d:I

    .line 43
    .line 44
    iget v10, p0, Lj;->c:I

    .line 45
    .line 46
    iget v11, p0, Lj;->b:I

    .line 47
    .line 48
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 49
    .line 50
    .line 51
    if-eq v11, v10, :cond_7

    .line 52
    .line 53
    add-int/2addr v11, v1

    .line 54
    goto :goto_1

    .line 55
    :cond_3
    invoke-static {p1}, Lw0;->c(Ljava/lang/Object;)V

    .line 56
    .line 57
    .line 58
    if-gt v4, v2, :cond_4

    .line 59
    .line 60
    sget-object p1, Lh0;->d:Lh0;

    .line 61
    .line 62
    goto :goto_0

    .line 63
    :cond_4
    new-instance p1, Lh0;

    .line 64
    .line 65
    add-int/lit8 v1, v4, -0x1

    .line 66
    .line 67
    invoke-direct {p1, v5, v1, v8}, Lf0;-><init>(III)V

    .line 68
    .line 69
    .line 70
    :goto_0
    invoke-static {p1}, Lw0;->b(Lh0;)Lf0;

    .line 71
    .line 72
    .line 73
    move-result-object p1

    .line 74
    iget-boolean v11, p1, Lf0;->a:Z

    .line 75
    .line 76
    iget v10, p1, Lf0;->b:I

    .line 77
    .line 78
    iget v1, p1, Lf0;->c:I

    .line 79
    .line 80
    if-lez v1, :cond_5

    .line 81
    .line 82
    if-le v11, v10, :cond_6

    .line 83
    .line 84
    :cond_5
    if-gez v1, :cond_7

    .line 85
    .line 86
    if-gt v10, v11, :cond_7

    .line 87
    .line 88
    :cond_6
    :goto_1
    new-instance p1, Ljava/lang/Integer;

    .line 89
    .line 90
    invoke-direct {p1, v11}, Ljava/lang/Integer;-><init>(I)V

    .line 91
    .line 92
    .line 93
    iput-object v0, p0, Lj;->f:Lt0;

    .line 94
    .line 95
    iput v11, p0, Lj;->b:I

    .line 96
    .line 97
    iput v10, p0, Lj;->c:I

    .line 98
    .line 99
    iput v1, p0, Lj;->d:I

    .line 100
    .line 101
    iput-byte v8, p0, Lj;->e:B

    .line 102
    .line 103
    invoke-virtual {v0, p1, p0}, Lt0;->d(Ljava/lang/Integer;Lo0;)V

    .line 104
    .line 105
    .line 106
    return-object v9

    .line 107
    :cond_7
    if-gt v4, v2, :cond_8

    .line 108
    .line 109
    sget-object p1, Lh0;->d:Lh0;

    .line 110
    .line 111
    goto :goto_2

    .line 112
    :cond_8
    new-instance p1, Lh0;

    .line 113
    .line 114
    sub-int/2addr v4, v8

    .line 115
    invoke-direct {p1, v8, v4, v8}, Lf0;-><init>(III)V

    .line 116
    .line 117
    .line 118
    :goto_2
    invoke-static {p1}, Lw0;->b(Lh0;)Lf0;

    .line 119
    .line 120
    .line 121
    move-result-object p1

    .line 122
    instance-of v1, p1, Ljava/util/Collection;

    .line 123
    .line 124
    sget-object v2, Lv;->a:Lv;

    .line 125
    .line 126
    if-eqz v1, :cond_b

    .line 127
    .line 128
    move-object v1, p1

    .line 129
    check-cast v1, Ljava/util/Collection;

    .line 130
    .line 131
    invoke-interface {v1}, Ljava/util/Collection;->size()I

    .line 132
    .line 133
    .line 134
    move-result v4

    .line 135
    if-eqz v4, :cond_f

    .line 136
    .line 137
    if-eq v4, v8, :cond_9

    .line 138
    .line 139
    new-instance v2, Ljava/util/ArrayList;

    .line 140
    .line 141
    invoke-direct {v2, v1}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V

    .line 142
    .line 143
    .line 144
    goto :goto_6

    .line 145
    :cond_9
    instance-of v2, p1, Ljava/util/List;

    .line 146
    .line 147
    if-eqz v2, :cond_a

    .line 148
    .line 149
    check-cast p1, Ljava/util/List;

    .line 150
    .line 151
    invoke-interface {p1, v5}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 152
    .line 153
    .line 154
    move-result-object p1

    .line 155
    goto :goto_3

    .line 156
    :cond_a
    invoke-interface {v1}, Ljava/util/Collection;->iterator()Ljava/util/Iterator;

    .line 157
    .line 158
    .line 159
    move-result-object p1

    .line 160
    invoke-interface {p1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 161
    .line 162
    .line 163
    move-result-object p1

    .line 164
    :goto_3
    invoke-static {p1}, Ljava/util/Collections;->singletonList(Ljava/lang/Object;)Ljava/util/List;

    .line 165
    .line 166
    .line 167
    move-result-object v2

    .line 168
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 169
    .line 170
    .line 171
    goto :goto_6

    .line 172
    :cond_b
    if-eqz v1, :cond_c

    .line 173
    .line 174
    check-cast p1, Ljava/util/Collection;

    .line 175
    .line 176
    new-instance v1, Ljava/util/ArrayList;

    .line 177
    .line 178
    invoke-direct {v1, p1}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V

    .line 179
    .line 180
    .line 181
    goto :goto_5

    .line 182
    :cond_c
    new-instance v1, Ljava/util/ArrayList;

    .line 183
    .line 184
    invoke-direct {v1}, Ljava/util/ArrayList;-><init>()V

    .line 185
    .line 186
    .line 187
    invoke-virtual {p1}, Lf0;->iterator()Ljava/util/Iterator;

    .line 188
    .line 189
    .line 190
    move-result-object p1

    .line 191
    :goto_4
    move-object v4, p1

    .line 192
    check-cast v4, Lg0;

    .line 193
    .line 194
    iget-boolean v10, v4, Lg0;->c:Z

    .line 195
    .line 196
    if-eqz v10, :cond_d

    .line 197
    .line 198
    invoke-virtual {v4}, Lg0;->next()Ljava/lang/Object;

    .line 199
    .line 200
    .line 201
    move-result-object v4

    .line 202
    invoke-virtual {v1, v4}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 203
    .line 204
    .line 205
    goto :goto_4

    .line 206
    :cond_d
    :goto_5
    invoke-interface {v1}, Ljava/util/List;->size()I

    .line 207
    .line 208
    .line 209
    move-result p1

    .line 210
    if-eqz p1, :cond_f

    .line 211
    .line 212
    if-eq p1, v8, :cond_e

    .line 213
    .line 214
    move-object v2, v1

    .line 215
    goto :goto_6

    .line 216
    :cond_e
    invoke-interface {v1, v5}, Ljava/util/List;->get(I)Ljava/lang/Object;

    .line 217
    .line 218
    .line 219
    move-result-object p1

    .line 220
    invoke-static {p1}, Ljava/util/Collections;->singletonList(Ljava/lang/Object;)Ljava/util/List;

    .line 221
    .line 222
    .line 223
    move-result-object v2

    .line 224
    invoke-virtual {v2}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 225
    .line 226
    .line 227
    :cond_f
    :goto_6
    iput-object v0, p0, Lj;->f:Lt0;

    .line 228
    .line 229
    iput-byte v7, p0, Lj;->e:B

    .line 230
    .line 231
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 232
    .line 233
    .line 234
    invoke-interface {v2}, Ljava/util/Collection;->isEmpty()Z

    .line 235
    .line 236
    .line 237
    move-result p1

    .line 238
    if-nez p1, :cond_10

    .line 239
    .line 240
    invoke-interface {v2}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    .line 241
    .line 242
    .line 243
    move-result-object p1

    .line 244
    invoke-interface {p1}, Ljava/util/Iterator;->hasNext()Z

    .line 245
    .line 246
    .line 247
    move-result v1

    .line 248
    if-nez v1, :cond_11

    .line 249
    .line 250
    :cond_10
    move-object p1, v3

    .line 251
    goto :goto_7

    .line 252
    :cond_11
    iput-object p1, v0, Lt0;->c:Ljava/util/Iterator;

    .line 253
    .line 254
    iput-byte v7, v0, Lt0;->a:B

    .line 255
    .line 256
    iput-object p0, v0, Lt0;->d:Lc;

    .line 257
    .line 258
    move-object p1, v9

    .line 259
    :goto_7
    if-eq p1, v9, :cond_13

    .line 260
    .line 261
    :goto_8
    invoke-static {}, Lfx/kotlin/coroutines/CoroutinesKt;->fibonacci()Ls0;

    .line 262
    .line 263
    .line 264
    move-result-object p1

    .line 265
    invoke-static {p1, v6}, Lu0;->f(Ls0;I)Ls0;

    .line 266
    .line 267
    .line 268
    move-result-object p1

    .line 269
    const/4 v1, 0x0

    .line 270
    iput-object v1, p0, Lj;->f:Lt0;

    .line 271
    .line 272
    iput-byte v6, p0, Lj;->e:B

    .line 273
    .line 274
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 275
    .line 276
    .line 277
    invoke-interface {p1}, Ls0;->iterator()Ljava/util/Iterator;

    .line 278
    .line 279
    .line 280
    move-result-object p1

    .line 281
    invoke-interface {p1}, Ljava/util/Iterator;->hasNext()Z

    .line 282
    .line 283
    .line 284
    move-result v1

    .line 285
    if-nez v1, :cond_12

    .line 286
    .line 287
    move-object p0, v3

    .line 288
    goto :goto_9

    .line 289
    :cond_12
    iput-object p1, v0, Lt0;->c:Ljava/util/Iterator;

    .line 290
    .line 291
    iput-byte v7, v0, Lt0;->a:B

    .line 292
    .line 293
    iput-object p0, v0, Lt0;->d:Lc;

    .line 294
    .line 295
    move-object p0, v9

    .line 296
    :goto_9
    if-ne p0, v9, :cond_14

    .line 297
    .line 298
    :cond_13
    return-object v9

    .line 299
    :cond_14
    return-object v3
.end method
