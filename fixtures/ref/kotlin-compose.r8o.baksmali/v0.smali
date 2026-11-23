.class public final Lv0;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public final a:Lx0;

.field public final b:Ln;

.field public c:Z

.field public final d:Ll2;

.field public final e:Z

.field public f:I

.field public g:I

.field public final h:Lm5;

.field public i:I

.field public j:I

.field public k:I

.field public l:I


# direct methods
.method public constructor <init>(Lx0;Ln;)V
    .registers 3

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lv0;->a:Lx0;

    .line 5
    .line 6
    iput-object p2, p0, Lv0;->b:Ln;

    .line 7
    .line 8
    new-instance p1, Ll2;

    .line 9
    .line 10
    invoke-direct {p1}, Ll2;-><init>()V

    .line 11
    .line 12
    .line 13
    iput-object p1, p0, Lv0;->d:Ll2;

    .line 14
    .line 15
    const/4 p1, 0x1

    .line 16
    iput-boolean p1, p0, Lv0;->e:Z

    .line 17
    .line 18
    new-instance p2, Lm5;

    .line 19
    .line 20
    invoke-direct {p2, p1}, Lm5;-><init>(B)V

    .line 21
    .line 22
    .line 23
    iput-object p2, p0, Lv0;->h:Lm5;

    .line 24
    .line 25
    const/4 p1, -0x1

    .line 26
    iput p1, p0, Lv0;->i:I

    .line 27
    .line 28
    iput p1, p0, Lv0;->j:I

    .line 29
    .line 30
    iput p1, p0, Lv0;->k:I

    .line 31
    .line 32
    return-void
.end method


# virtual methods
.method public final a()V
    .registers 3

    .line 1
    invoke-virtual {p0}, Lv0;->c()V

    .line 2
    .line 3
    .line 4
    iget-object v0, p0, Lv0;->h:Lm5;

    .line 5
    .line 6
    iget-object v0, v0, Lm5;->a:Ljava/util/ArrayList;

    .line 7
    .line 8
    invoke-virtual {v0}, Ljava/util/ArrayList;->isEmpty()Z

    .line 9
    .line 10
    .line 11
    move-result v1

    .line 12
    if-nez v1, :cond_0

    .line 13
    .line 14
    invoke-virtual {v0}, Ljava/util/ArrayList;->size()I

    .line 15
    .line 16
    .line 17
    move-result p0

    .line 18
    add-int/lit8 p0, p0, -0x1

    .line 19
    .line 20
    invoke-virtual {v0, p0}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    .line 21
    .line 22
    .line 23
    return-void

    .line 24
    :cond_0
    iget v0, p0, Lv0;->g:I

    .line 25
    .line 26
    add-int/lit8 v0, v0, 0x1

    .line 27
    .line 28
    iput v0, p0, Lv0;->g:I

    .line 29
    .line 30
    return-void
.end method

.method public final b()V
    .registers 21

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget-object v1, v0, Lv0;->h:Lm5;

    .line 4
    .line 5
    iget-object v1, v1, Lm5;->a:Ljava/util/ArrayList;

    .line 6
    .line 7
    iget v2, v0, Lv0;->g:I

    .line 8
    .line 9
    iget-object v3, v0, Lv0;->b:Ln;

    .line 10
    .line 11
    const-string v5, ")."

    .line 12
    .line 13
    const-string v6, " object arguments ("

    .line 14
    .line 15
    const-string v7, ") and "

    .line 16
    .line 17
    const-string v8, " int arguments ("

    .line 18
    .line 19
    const-string v9, ". Not all arguments were provided. Missing "

    .line 20
    .line 21
    const-string v10, "Error while pushing "

    .line 22
    .line 23
    const-string v11, ", "

    .line 24
    .line 25
    const/4 v13, 0x0

    .line 26
    if-lez v2, :cond_7

    .line 27
    .line 28
    iget-object v14, v3, Ln;->c:Lz4;

    .line 29
    .line 30
    sget-object v15, Lw4;->c:Lw4;

    .line 31
    .line 32
    const/16 v16, 0x0

    .line 33
    .line 34
    iget v4, v15, Lx4;->b:I

    .line 35
    .line 36
    invoke-virtual {v14, v15}, Lz4;->j(Lx4;)V

    .line 37
    .line 38
    .line 39
    invoke-static {v14, v13, v2}, Lk7;->f(Lz4;II)V

    .line 40
    .line 41
    .line 42
    iget v2, v14, Lz4;->i:I

    .line 43
    .line 44
    const/16 v17, 0x1

    .line 45
    .line 46
    iget v12, v15, Lx4;->a:I

    .line 47
    .line 48
    invoke-static {v12}, Lz4;->e(I)I

    .line 49
    .line 50
    .line 51
    move-result v13

    .line 52
    if-ne v2, v13, :cond_0

    .line 53
    .line 54
    iget v2, v14, Lz4;->j:I

    .line 55
    .line 56
    invoke-static {v4}, Lz4;->e(I)I

    .line 57
    .line 58
    .line 59
    move-result v13

    .line 60
    if-ne v2, v13, :cond_0

    .line 61
    .line 62
    const/4 v2, 0x0

    .line 63
    iput v2, v0, Lv0;->g:I

    .line 64
    .line 65
    goto :goto_2

    .line 66
    :cond_0
    new-instance v0, Ljava/lang/StringBuilder;

    .line 67
    .line 68
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 69
    .line 70
    .line 71
    const/4 v1, 0x0

    .line 72
    const/4 v2, 0x0

    .line 73
    :goto_0
    if-ge v2, v12, :cond_3

    .line 74
    .line 75
    shl-int v3, v17, v2

    .line 76
    .line 77
    iget v13, v14, Lz4;->i:I

    .line 78
    .line 79
    and-int/2addr v3, v13

    .line 80
    if-eqz v3, :cond_2

    .line 81
    .line 82
    if-lez v1, :cond_1

    .line 83
    .line 84
    invoke-virtual {v0, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 85
    .line 86
    .line 87
    :cond_1
    invoke-virtual {v15, v2}, Lw4;->b(I)Ljava/lang/String;

    .line 88
    .line 89
    .line 90
    move-result-object v3

    .line 91
    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 92
    .line 93
    .line 94
    add-int/lit8 v1, v1, 0x1

    .line 95
    .line 96
    :cond_2
    add-int/lit8 v2, v2, 0x1

    .line 97
    .line 98
    goto :goto_0

    .line 99
    :cond_3
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 100
    .line 101
    .line 102
    move-result-object v0

    .line 103
    new-instance v2, Ljava/lang/StringBuilder;

    .line 104
    .line 105
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    .line 106
    .line 107
    .line 108
    const/4 v3, 0x0

    .line 109
    const/4 v13, 0x0

    .line 110
    :goto_1
    if-ge v13, v4, :cond_6

    .line 111
    .line 112
    shl-int v12, v17, v13

    .line 113
    .line 114
    move/from16 v19, v4

    .line 115
    .line 116
    iget v4, v14, Lz4;->j:I

    .line 117
    .line 118
    and-int/2addr v12, v4

    .line 119
    if-eqz v12, :cond_5

    .line 120
    .line 121
    if-lez v1, :cond_4

    .line 122
    .line 123
    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 124
    .line 125
    .line 126
    :cond_4
    invoke-virtual {v15, v13}, Lx4;->c(I)Ljava/lang/String;

    .line 127
    .line 128
    .line 129
    move-result-object v4

    .line 130
    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 131
    .line 132
    .line 133
    add-int/lit8 v3, v3, 0x1

    .line 134
    .line 135
    :cond_5
    add-int/lit8 v13, v13, 0x1

    .line 136
    .line 137
    move/from16 v4, v19

    .line 138
    .line 139
    goto :goto_1

    .line 140
    :cond_6
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 141
    .line 142
    .line 143
    move-result-object v2

    .line 144
    new-instance v4, Ljava/lang/StringBuilder;

    .line 145
    .line 146
    invoke-direct {v4, v10}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 147
    .line 148
    .line 149
    invoke-virtual {v4, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 150
    .line 151
    .line 152
    invoke-virtual {v4, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 153
    .line 154
    .line 155
    invoke-virtual {v4, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 156
    .line 157
    .line 158
    invoke-virtual {v4, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 159
    .line 160
    .line 161
    invoke-static {v4, v0, v7, v3, v6}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 162
    .line 163
    .line 164
    invoke-static {v4, v2, v5}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 165
    .line 166
    .line 167
    throw v16

    .line 168
    :cond_7
    const/16 v16, 0x0

    .line 169
    .line 170
    const/16 v17, 0x1

    .line 171
    .line 172
    :goto_2
    invoke-virtual {v1}, Ljava/util/ArrayList;->isEmpty()Z

    .line 173
    .line 174
    .line 175
    move-result v0

    .line 176
    if-nez v0, :cond_11

    .line 177
    .line 178
    invoke-virtual {v1}, Ljava/util/ArrayList;->size()I

    .line 179
    .line 180
    .line 181
    move-result v0

    .line 182
    new-array v2, v0, [Ljava/lang/Object;

    .line 183
    .line 184
    const/4 v4, 0x0

    .line 185
    :goto_3
    if-ge v4, v0, :cond_8

    .line 186
    .line 187
    invoke-virtual {v1, v4}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 188
    .line 189
    .line 190
    move-result-object v12

    .line 191
    aput-object v12, v2, v4

    .line 192
    .line 193
    add-int/lit8 v4, v4, 0x1

    .line 194
    .line 195
    goto :goto_3

    .line 196
    :cond_8
    invoke-virtual {v3}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 197
    .line 198
    .line 199
    if-eqz v0, :cond_9

    .line 200
    .line 201
    iget-object v0, v3, Ln;->c:Lz4;

    .line 202
    .line 203
    sget-object v3, Li4;->c:Li4;

    .line 204
    .line 205
    iget v4, v3, Lx4;->b:I

    .line 206
    .line 207
    iget v12, v3, Lx4;->a:I

    .line 208
    .line 209
    invoke-virtual {v0, v3}, Lz4;->j(Lx4;)V

    .line 210
    .line 211
    .line 212
    const/4 v13, 0x0

    .line 213
    invoke-static {v0, v13, v2}, Lk7;->g(Lz4;ILjava/lang/Object;)V

    .line 214
    .line 215
    .line 216
    iget v2, v0, Lz4;->i:I

    .line 217
    .line 218
    invoke-static {v12}, Lz4;->e(I)I

    .line 219
    .line 220
    .line 221
    move-result v14

    .line 222
    if-ne v2, v14, :cond_a

    .line 223
    .line 224
    iget v2, v0, Lz4;->j:I

    .line 225
    .line 226
    invoke-static {v4}, Lz4;->e(I)I

    .line 227
    .line 228
    .line 229
    move-result v14

    .line 230
    if-ne v2, v14, :cond_a

    .line 231
    .line 232
    :cond_9
    invoke-virtual {v1}, Ljava/util/ArrayList;->clear()V

    .line 233
    .line 234
    .line 235
    return-void

    .line 236
    :cond_a
    new-instance v1, Ljava/lang/StringBuilder;

    .line 237
    .line 238
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 239
    .line 240
    .line 241
    move v2, v13

    .line 242
    move v14, v2

    .line 243
    :goto_4
    if-ge v2, v12, :cond_d

    .line 244
    .line 245
    shl-int v15, v17, v2

    .line 246
    .line 247
    iget v13, v0, Lz4;->i:I

    .line 248
    .line 249
    and-int/2addr v15, v13

    .line 250
    if-eqz v15, :cond_c

    .line 251
    .line 252
    if-lez v14, :cond_b

    .line 253
    .line 254
    invoke-virtual {v1, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 255
    .line 256
    .line 257
    :cond_b
    invoke-virtual {v3, v2}, Lx4;->b(I)Ljava/lang/String;

    .line 258
    .line 259
    .line 260
    move-result-object v13

    .line 261
    invoke-virtual {v1, v13}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 262
    .line 263
    .line 264
    add-int/lit8 v14, v14, 0x1

    .line 265
    .line 266
    :cond_c
    add-int/lit8 v2, v2, 0x1

    .line 267
    .line 268
    goto :goto_4

    .line 269
    :cond_d
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 270
    .line 271
    .line 272
    move-result-object v1

    .line 273
    new-instance v2, Ljava/lang/StringBuilder;

    .line 274
    .line 275
    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    .line 276
    .line 277
    .line 278
    const/4 v12, 0x0

    .line 279
    const/4 v13, 0x0

    .line 280
    :goto_5
    if-ge v13, v4, :cond_10

    .line 281
    .line 282
    shl-int v15, v17, v13

    .line 283
    .line 284
    move/from16 v18, v4

    .line 285
    .line 286
    iget v4, v0, Lz4;->j:I

    .line 287
    .line 288
    and-int/2addr v15, v4

    .line 289
    if-eqz v15, :cond_f

    .line 290
    .line 291
    if-lez v14, :cond_e

    .line 292
    .line 293
    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 294
    .line 295
    .line 296
    :cond_e
    invoke-virtual {v3, v13}, Li4;->c(I)Ljava/lang/String;

    .line 297
    .line 298
    .line 299
    move-result-object v4

    .line 300
    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 301
    .line 302
    .line 303
    add-int/lit8 v12, v12, 0x1

    .line 304
    .line 305
    :cond_f
    add-int/lit8 v13, v13, 0x1

    .line 306
    .line 307
    move/from16 v4, v18

    .line 308
    .line 309
    goto :goto_5

    .line 310
    :cond_10
    invoke-virtual {v2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 311
    .line 312
    .line 313
    move-result-object v0

    .line 314
    new-instance v2, Ljava/lang/StringBuilder;

    .line 315
    .line 316
    invoke-direct {v2, v10}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 317
    .line 318
    .line 319
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 320
    .line 321
    .line 322
    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 323
    .line 324
    .line 325
    invoke-virtual {v2, v14}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 326
    .line 327
    .line 328
    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 329
    .line 330
    .line 331
    invoke-static {v2, v1, v7, v12, v6}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 332
    .line 333
    .line 334
    invoke-static {v2, v0, v5}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 335
    .line 336
    .line 337
    throw v16

    .line 338
    :cond_11
    return-void
.end method

.method public final c()V
    .registers 21

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget v1, v0, Lv0;->l:I

    .line 4
    .line 5
    if-lez v1, :cond_f

    .line 6
    .line 7
    iget v2, v0, Lv0;->i:I

    .line 8
    .line 9
    iget-object v3, v0, Lv0;->b:Ln;

    .line 10
    .line 11
    const-string v5, ")."

    .line 12
    .line 13
    const-string v6, " object arguments ("

    .line 14
    .line 15
    const-string v7, ") and "

    .line 16
    .line 17
    const-string v8, " int arguments ("

    .line 18
    .line 19
    const-string v9, ". Not all arguments were provided. Missing "

    .line 20
    .line 21
    const-string v10, "Error while pushing "

    .line 22
    .line 23
    const/4 v11, 0x1

    .line 24
    const-string v12, ", "

    .line 25
    .line 26
    const/4 v13, -0x1

    .line 27
    const/4 v14, 0x0

    .line 28
    if-ltz v2, :cond_7

    .line 29
    .line 30
    invoke-virtual {v0}, Lv0;->b()V

    .line 31
    .line 32
    .line 33
    iget-object v3, v3, Ln;->c:Lz4;

    .line 34
    .line 35
    sget-object v15, Ls4;->c:Ls4;

    .line 36
    .line 37
    const/16 v16, 0x0

    .line 38
    .line 39
    iget v4, v15, Lx4;->b:I

    .line 40
    .line 41
    invoke-virtual {v3, v15}, Lz4;->j(Lx4;)V

    .line 42
    .line 43
    .line 44
    invoke-static {v3, v14, v2}, Lk7;->f(Lz4;II)V

    .line 45
    .line 46
    .line 47
    invoke-static {v3, v11, v1}, Lk7;->f(Lz4;II)V

    .line 48
    .line 49
    .line 50
    iget v1, v3, Lz4;->i:I

    .line 51
    .line 52
    iget v2, v15, Lx4;->a:I

    .line 53
    .line 54
    invoke-static {v2}, Lz4;->e(I)I

    .line 55
    .line 56
    .line 57
    move-result v14

    .line 58
    if-ne v1, v14, :cond_0

    .line 59
    .line 60
    iget v1, v3, Lz4;->j:I

    .line 61
    .line 62
    invoke-static {v4}, Lz4;->e(I)I

    .line 63
    .line 64
    .line 65
    move-result v14

    .line 66
    if-ne v1, v14, :cond_0

    .line 67
    .line 68
    iput v13, v0, Lv0;->i:I

    .line 69
    .line 70
    :goto_0
    const/4 v1, 0x0

    .line 71
    goto/16 :goto_3

    .line 72
    .line 73
    :cond_0
    new-instance v0, Ljava/lang/StringBuilder;

    .line 74
    .line 75
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 76
    .line 77
    .line 78
    const/4 v1, 0x0

    .line 79
    const/4 v13, 0x0

    .line 80
    :goto_1
    if-ge v1, v2, :cond_3

    .line 81
    .line 82
    shl-int v14, v11, v1

    .line 83
    .line 84
    move/from16 v18, v11

    .line 85
    .line 86
    iget v11, v3, Lz4;->i:I

    .line 87
    .line 88
    and-int/2addr v14, v11

    .line 89
    if-eqz v14, :cond_2

    .line 90
    .line 91
    if-lez v13, :cond_1

    .line 92
    .line 93
    invoke-virtual {v0, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 94
    .line 95
    .line 96
    :cond_1
    invoke-virtual {v15, v1}, Ls4;->b(I)Ljava/lang/String;

    .line 97
    .line 98
    .line 99
    move-result-object v11

    .line 100
    invoke-virtual {v0, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 101
    .line 102
    .line 103
    add-int/lit8 v13, v13, 0x1

    .line 104
    .line 105
    :cond_2
    add-int/lit8 v1, v1, 0x1

    .line 106
    .line 107
    move/from16 v11, v18

    .line 108
    .line 109
    goto :goto_1

    .line 110
    :cond_3
    move/from16 v18, v11

    .line 111
    .line 112
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 113
    .line 114
    .line 115
    move-result-object v0

    .line 116
    new-instance v1, Ljava/lang/StringBuilder;

    .line 117
    .line 118
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 119
    .line 120
    .line 121
    const/4 v2, 0x0

    .line 122
    const/4 v14, 0x0

    .line 123
    :goto_2
    if-ge v14, v4, :cond_6

    .line 124
    .line 125
    shl-int v11, v18, v14

    .line 126
    .line 127
    move/from16 v19, v4

    .line 128
    .line 129
    iget v4, v3, Lz4;->j:I

    .line 130
    .line 131
    and-int/2addr v11, v4

    .line 132
    if-eqz v11, :cond_5

    .line 133
    .line 134
    if-lez v13, :cond_4

    .line 135
    .line 136
    invoke-virtual {v1, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 137
    .line 138
    .line 139
    :cond_4
    invoke-virtual {v15, v14}, Lx4;->c(I)Ljava/lang/String;

    .line 140
    .line 141
    .line 142
    move-result-object v4

    .line 143
    invoke-virtual {v1, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 144
    .line 145
    .line 146
    add-int/lit8 v2, v2, 0x1

    .line 147
    .line 148
    :cond_5
    add-int/lit8 v14, v14, 0x1

    .line 149
    .line 150
    move/from16 v4, v19

    .line 151
    .line 152
    goto :goto_2

    .line 153
    :cond_6
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 154
    .line 155
    .line 156
    move-result-object v1

    .line 157
    new-instance v3, Ljava/lang/StringBuilder;

    .line 158
    .line 159
    invoke-direct {v3, v10}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 160
    .line 161
    .line 162
    invoke-virtual {v3, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 163
    .line 164
    .line 165
    invoke-virtual {v3, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 166
    .line 167
    .line 168
    invoke-virtual {v3, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 169
    .line 170
    .line 171
    invoke-virtual {v3, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 172
    .line 173
    .line 174
    invoke-static {v3, v0, v7, v2, v6}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 175
    .line 176
    .line 177
    invoke-static {v3, v1, v5}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 178
    .line 179
    .line 180
    throw v16

    .line 181
    :cond_7
    move/from16 v18, v11

    .line 182
    .line 183
    const/16 v16, 0x0

    .line 184
    .line 185
    iget v2, v0, Lv0;->k:I

    .line 186
    .line 187
    iget v4, v0, Lv0;->j:I

    .line 188
    .line 189
    invoke-virtual {v0}, Lv0;->b()V

    .line 190
    .line 191
    .line 192
    iget-object v3, v3, Ln;->c:Lz4;

    .line 193
    .line 194
    sget-object v11, Lq4;->c:Lq4;

    .line 195
    .line 196
    iget v14, v11, Lx4;->b:I

    .line 197
    .line 198
    invoke-virtual {v3, v11}, Lz4;->j(Lx4;)V

    .line 199
    .line 200
    .line 201
    move/from16 v15, v18

    .line 202
    .line 203
    invoke-static {v3, v15, v2}, Lk7;->f(Lz4;II)V

    .line 204
    .line 205
    .line 206
    const/4 v2, 0x0

    .line 207
    invoke-static {v3, v2, v4}, Lk7;->f(Lz4;II)V

    .line 208
    .line 209
    .line 210
    const/4 v2, 0x2

    .line 211
    invoke-static {v3, v2, v1}, Lk7;->f(Lz4;II)V

    .line 212
    .line 213
    .line 214
    iget v1, v3, Lz4;->i:I

    .line 215
    .line 216
    iget v2, v11, Lx4;->a:I

    .line 217
    .line 218
    invoke-static {v2}, Lz4;->e(I)I

    .line 219
    .line 220
    .line 221
    move-result v4

    .line 222
    if-ne v1, v4, :cond_8

    .line 223
    .line 224
    iget v1, v3, Lz4;->j:I

    .line 225
    .line 226
    invoke-static {v14}, Lz4;->e(I)I

    .line 227
    .line 228
    .line 229
    move-result v4

    .line 230
    if-ne v1, v4, :cond_8

    .line 231
    .line 232
    iput v13, v0, Lv0;->j:I

    .line 233
    .line 234
    iput v13, v0, Lv0;->k:I

    .line 235
    .line 236
    goto/16 :goto_0

    .line 237
    .line 238
    :goto_3
    iput v1, v0, Lv0;->l:I

    .line 239
    .line 240
    return-void

    .line 241
    :cond_8
    const/4 v1, 0x0

    .line 242
    new-instance v0, Ljava/lang/StringBuilder;

    .line 243
    .line 244
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 245
    .line 246
    .line 247
    move v4, v1

    .line 248
    move v13, v4

    .line 249
    :goto_4
    if-ge v4, v2, :cond_b

    .line 250
    .line 251
    const/16 v18, 0x1

    .line 252
    .line 253
    shl-int v15, v18, v4

    .line 254
    .line 255
    iget v1, v3, Lz4;->i:I

    .line 256
    .line 257
    and-int/2addr v15, v1

    .line 258
    if-eqz v15, :cond_a

    .line 259
    .line 260
    if-lez v13, :cond_9

    .line 261
    .line 262
    invoke-virtual {v0, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 263
    .line 264
    .line 265
    :cond_9
    invoke-virtual {v11, v4}, Lq4;->b(I)Ljava/lang/String;

    .line 266
    .line 267
    .line 268
    move-result-object v1

    .line 269
    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 270
    .line 271
    .line 272
    add-int/lit8 v13, v13, 0x1

    .line 273
    .line 274
    :cond_a
    add-int/lit8 v4, v4, 0x1

    .line 275
    .line 276
    goto :goto_4

    .line 277
    :cond_b
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 278
    .line 279
    .line 280
    move-result-object v0

    .line 281
    new-instance v1, Ljava/lang/StringBuilder;

    .line 282
    .line 283
    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    .line 284
    .line 285
    .line 286
    const/4 v2, 0x0

    .line 287
    const/4 v4, 0x0

    .line 288
    :goto_5
    if-ge v2, v14, :cond_e

    .line 289
    .line 290
    const/16 v18, 0x1

    .line 291
    .line 292
    shl-int v15, v18, v2

    .line 293
    .line 294
    move/from16 v17, v14

    .line 295
    .line 296
    iget v14, v3, Lz4;->j:I

    .line 297
    .line 298
    and-int/2addr v15, v14

    .line 299
    if-eqz v15, :cond_d

    .line 300
    .line 301
    if-lez v13, :cond_c

    .line 302
    .line 303
    invoke-virtual {v1, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 304
    .line 305
    .line 306
    :cond_c
    invoke-virtual {v11, v2}, Lx4;->c(I)Ljava/lang/String;

    .line 307
    .line 308
    .line 309
    move-result-object v14

    .line 310
    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 311
    .line 312
    .line 313
    add-int/lit8 v4, v4, 0x1

    .line 314
    .line 315
    :cond_d
    add-int/lit8 v2, v2, 0x1

    .line 316
    .line 317
    move/from16 v14, v17

    .line 318
    .line 319
    goto :goto_5

    .line 320
    :cond_e
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 321
    .line 322
    .line 323
    move-result-object v1

    .line 324
    new-instance v2, Ljava/lang/StringBuilder;

    .line 325
    .line 326
    invoke-direct {v2, v10}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 327
    .line 328
    .line 329
    invoke-virtual {v2, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 330
    .line 331
    .line 332
    invoke-virtual {v2, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 333
    .line 334
    .line 335
    invoke-virtual {v2, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 336
    .line 337
    .line 338
    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 339
    .line 340
    .line 341
    invoke-static {v2, v0, v7, v4, v6}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 342
    .line 343
    .line 344
    invoke-static {v2, v1, v5}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 345
    .line 346
    .line 347
    throw v16

    .line 348
    :cond_f
    return-void
.end method

.method public final d(Z)V
    .registers 13

    .line 1
    iget-object v0, p0, Lv0;->a:Lx0;

    .line 2
    .line 3
    iget-object v0, v0, Lx0;->w:Le6;

    .line 4
    .line 5
    if-eqz p1, :cond_0

    .line 6
    .line 7
    iget p1, v0, Le6;->i:I

    .line 8
    .line 9
    goto :goto_0

    .line 10
    :cond_0
    iget p1, v0, Le6;->g:I

    .line 11
    .line 12
    :goto_0
    iget v0, p0, Lv0;->f:I

    .line 13
    .line 14
    sub-int v0, p1, v0

    .line 15
    .line 16
    const/4 v1, 0x0

    .line 17
    if-ltz v0, :cond_9

    .line 18
    .line 19
    if-lez v0, :cond_8

    .line 20
    .line 21
    iget-object v2, p0, Lv0;->b:Ln;

    .line 22
    .line 23
    iget-object v2, v2, Ln;->c:Lz4;

    .line 24
    .line 25
    sget-object v3, Lg4;->c:Lg4;

    .line 26
    .line 27
    iget v4, v3, Lx4;->b:I

    .line 28
    .line 29
    invoke-virtual {v2, v3}, Lz4;->j(Lx4;)V

    .line 30
    .line 31
    .line 32
    const/4 v5, 0x0

    .line 33
    invoke-static {v2, v5, v0}, Lk7;->f(Lz4;II)V

    .line 34
    .line 35
    .line 36
    iget v0, v2, Lz4;->i:I

    .line 37
    .line 38
    iget v6, v3, Lx4;->a:I

    .line 39
    .line 40
    invoke-static {v6}, Lz4;->e(I)I

    .line 41
    .line 42
    .line 43
    move-result v7

    .line 44
    if-ne v0, v7, :cond_1

    .line 45
    .line 46
    iget v0, v2, Lz4;->j:I

    .line 47
    .line 48
    invoke-static {v4}, Lz4;->e(I)I

    .line 49
    .line 50
    .line 51
    move-result v7

    .line 52
    if-ne v0, v7, :cond_1

    .line 53
    .line 54
    iput p1, p0, Lv0;->f:I

    .line 55
    .line 56
    return-void

    .line 57
    :cond_1
    new-instance p0, Ljava/lang/StringBuilder;

    .line 58
    .line 59
    invoke-direct {p0}, Ljava/lang/StringBuilder;-><init>()V

    .line 60
    .line 61
    .line 62
    move p1, v5

    .line 63
    move v0, p1

    .line 64
    :goto_1
    const/4 v7, 0x1

    .line 65
    const-string v8, ", "

    .line 66
    .line 67
    if-ge p1, v6, :cond_4

    .line 68
    .line 69
    shl-int/2addr v7, p1

    .line 70
    iget v9, v2, Lz4;->i:I

    .line 71
    .line 72
    and-int/2addr v7, v9

    .line 73
    if-eqz v7, :cond_3

    .line 74
    .line 75
    if-lez v0, :cond_2

    .line 76
    .line 77
    invoke-virtual {p0, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 78
    .line 79
    .line 80
    :cond_2
    invoke-virtual {v3, p1}, Lg4;->b(I)Ljava/lang/String;

    .line 81
    .line 82
    .line 83
    move-result-object v7

    .line 84
    invoke-virtual {p0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 85
    .line 86
    .line 87
    add-int/lit8 v0, v0, 0x1

    .line 88
    .line 89
    :cond_3
    add-int/lit8 p1, p1, 0x1

    .line 90
    .line 91
    goto :goto_1

    .line 92
    :cond_4
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 93
    .line 94
    .line 95
    move-result-object p0

    .line 96
    new-instance p1, Ljava/lang/StringBuilder;

    .line 97
    .line 98
    invoke-direct {p1}, Ljava/lang/StringBuilder;-><init>()V

    .line 99
    .line 100
    .line 101
    move v6, v5

    .line 102
    :goto_2
    if-ge v5, v4, :cond_7

    .line 103
    .line 104
    shl-int v9, v7, v5

    .line 105
    .line 106
    iget v10, v2, Lz4;->j:I

    .line 107
    .line 108
    and-int/2addr v9, v10

    .line 109
    if-eqz v9, :cond_6

    .line 110
    .line 111
    if-lez v0, :cond_5

    .line 112
    .line 113
    invoke-virtual {p1, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 114
    .line 115
    .line 116
    :cond_5
    invoke-virtual {v3, v5}, Lx4;->c(I)Ljava/lang/String;

    .line 117
    .line 118
    .line 119
    move-result-object v9

    .line 120
    invoke-virtual {p1, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 121
    .line 122
    .line 123
    add-int/lit8 v6, v6, 0x1

    .line 124
    .line 125
    :cond_6
    add-int/lit8 v5, v5, 0x1

    .line 126
    .line 127
    goto :goto_2

    .line 128
    :cond_7
    invoke-virtual {p1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 129
    .line 130
    .line 131
    move-result-object p1

    .line 132
    new-instance v2, Ljava/lang/StringBuilder;

    .line 133
    .line 134
    const-string v4, "Error while pushing "

    .line 135
    .line 136
    invoke-direct {v2, v4}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 137
    .line 138
    .line 139
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 140
    .line 141
    .line 142
    const-string v3, ". Not all arguments were provided. Missing "

    .line 143
    .line 144
    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 145
    .line 146
    .line 147
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 148
    .line 149
    .line 150
    const-string v0, " int arguments ("

    .line 151
    .line 152
    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 153
    .line 154
    .line 155
    const-string v0, ") and "

    .line 156
    .line 157
    const-string v3, " object arguments ("

    .line 158
    .line 159
    invoke-static {v2, p0, v0, v6, v3}, Lw0;->c(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V

    .line 160
    .line 161
    .line 162
    const-string p0, ")."

    .line 163
    .line 164
    invoke-static {v2, p1, p0}, Lw0;->b(Ljava/lang/StringBuilder;Ljava/lang/String;Ljava/lang/String;)V

    .line 165
    .line 166
    .line 167
    throw v1

    .line 168
    :cond_8
    return-void

    .line 169
    :cond_9
    const-string p0, "Tried to seek backward"

    .line 170
    .line 171
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 172
    .line 173
    .line 174
    throw v1
.end method

.method public final e(II)V
    .registers 4

    .line 1
    if-lez p2, :cond_3

    .line 2
    .line 3
    if-ltz p1, :cond_0

    .line 4
    .line 5
    const/4 v0, 0x1

    .line 6
    goto :goto_0

    .line 7
    :cond_0
    const/4 v0, 0x0

    .line 8
    :goto_0
    if-eqz v0, :cond_2

    .line 9
    .line 10
    iget v0, p0, Lv0;->i:I

    .line 11
    .line 12
    if-ne v0, p1, :cond_1

    .line 13
    .line 14
    iget p1, p0, Lv0;->l:I

    .line 15
    .line 16
    add-int/2addr p1, p2

    .line 17
    iput p1, p0, Lv0;->l:I

    .line 18
    .line 19
    return-void

    .line 20
    :cond_1
    invoke-virtual {p0}, Lv0;->c()V

    .line 21
    .line 22
    .line 23
    iput p1, p0, Lv0;->i:I

    .line 24
    .line 25
    iput p2, p0, Lv0;->l:I

    .line 26
    .line 27
    return-void

    .line 28
    :cond_2
    new-instance p0, Ljava/lang/StringBuilder;

    .line 29
    .line 30
    const-string p2, "Invalid remove index "

    .line 31
    .line 32
    invoke-direct {p0, p2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 33
    .line 34
    .line 35
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 36
    .line 37
    .line 38
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 39
    .line 40
    .line 41
    move-result-object p0

    .line 42
    invoke-static {p0}, Lm2;->b(Ljava/lang/String;)V

    .line 43
    .line 44
    .line 45
    const/4 p0, 0x0

    .line 46
    throw p0

    .line 47
    :cond_3
    return-void
.end method
