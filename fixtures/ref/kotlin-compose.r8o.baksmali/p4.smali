.class public final Lp4;
.super Lx4;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# static fields
.field public static final c:Lp4;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 1
    new-instance v0, Lp4;

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    const/4 v2, 0x2

    .line 5
    const/4 v3, 0x1

    .line 6
    invoke-direct {v0, v3, v1, v2}, Lx4;-><init>(III)V

    .line 7
    .line 8
    .line 9
    sput-object v0, Lp4;->c:Lp4;

    .line 10
    .line 11
    return-void
.end method


# virtual methods
.method public final a(Ly4;Lb4;Lh6;La1;)V
    .registers 23

    .line 1
    move-object/from16 v0, p3

    .line 2
    .line 3
    const/4 v1, 0x0

    .line 4
    move-object/from16 v2, p1

    .line 5
    .line 6
    invoke-virtual {v2, v1}, Ly4;->a(I)I

    .line 7
    .line 8
    .line 9
    move-result v2

    .line 10
    iget v3, v0, Lh6;->n:I

    .line 11
    .line 12
    const/4 v4, 0x0

    .line 13
    if-nez v3, :cond_b

    .line 14
    .line 15
    const-string v3, "Parameter offset is out of bounds"

    .line 16
    .line 17
    if-ltz v2, :cond_a

    .line 18
    .line 19
    if-eqz v2, :cond_8

    .line 20
    .line 21
    iget v5, v0, Lh6;->t:I

    .line 22
    .line 23
    iget v6, v0, Lh6;->v:I

    .line 24
    .line 25
    iget v7, v0, Lh6;->u:I

    .line 26
    .line 27
    move v8, v5

    .line 28
    :goto_0
    iget-object v9, v0, Lh6;->b:[I

    .line 29
    .line 30
    if-lez v2, :cond_1

    .line 31
    .line 32
    invoke-virtual {v0, v8}, Lh6;->p(I)I

    .line 33
    .line 34
    .line 35
    move-result v10

    .line 36
    mul-int/lit8 v10, v10, 0x5

    .line 37
    .line 38
    add-int/lit8 v10, v10, 0x3

    .line 39
    .line 40
    aget v9, v9, v10

    .line 41
    .line 42
    add-int/2addr v8, v9

    .line 43
    if-gt v8, v7, :cond_0

    .line 44
    .line 45
    add-int/lit8 v2, v2, -0x1

    .line 46
    .line 47
    goto :goto_0

    .line 48
    :cond_0
    invoke-static {v3}, Lm2;->b(Ljava/lang/String;)V

    .line 49
    .line 50
    .line 51
    throw v4

    .line 52
    :cond_1
    invoke-virtual {v0, v8}, Lh6;->p(I)I

    .line 53
    .line 54
    .line 55
    move-result v2

    .line 56
    mul-int/lit8 v2, v2, 0x5

    .line 57
    .line 58
    add-int/lit8 v2, v2, 0x3

    .line 59
    .line 60
    aget v2, v9, v2

    .line 61
    .line 62
    iget-object v3, v0, Lh6;->b:[I

    .line 63
    .line 64
    iget v7, v0, Lh6;->t:I

    .line 65
    .line 66
    invoke-virtual {v0, v7}, Lh6;->p(I)I

    .line 67
    .line 68
    .line 69
    move-result v7

    .line 70
    invoke-virtual {v0, v3, v7}, Lh6;->f([II)I

    .line 71
    .line 72
    .line 73
    move-result v3

    .line 74
    iget-object v7, v0, Lh6;->b:[I

    .line 75
    .line 76
    invoke-virtual {v0, v8}, Lh6;->p(I)I

    .line 77
    .line 78
    .line 79
    move-result v9

    .line 80
    invoke-virtual {v0, v7, v9}, Lh6;->f([II)I

    .line 81
    .line 82
    .line 83
    move-result v7

    .line 84
    iget-object v9, v0, Lh6;->b:[I

    .line 85
    .line 86
    add-int/2addr v8, v2

    .line 87
    invoke-virtual {v0, v8}, Lh6;->p(I)I

    .line 88
    .line 89
    .line 90
    move-result v10

    .line 91
    invoke-virtual {v0, v9, v10}, Lh6;->f([II)I

    .line 92
    .line 93
    .line 94
    move-result v9

    .line 95
    sub-int v10, v9, v7

    .line 96
    .line 97
    iget v11, v0, Lh6;->t:I

    .line 98
    .line 99
    add-int/lit8 v11, v11, -0x1

    .line 100
    .line 101
    invoke-static {v11, v1}, Ljava/lang/Math;->max(II)I

    .line 102
    .line 103
    .line 104
    move-result v11

    .line 105
    invoke-virtual {v0, v10, v11}, Lh6;->t(II)V

    .line 106
    .line 107
    .line 108
    invoke-virtual {v0, v2}, Lh6;->s(I)V

    .line 109
    .line 110
    .line 111
    iget-object v11, v0, Lh6;->b:[I

    .line 112
    .line 113
    invoke-virtual {v0, v8}, Lh6;->p(I)I

    .line 114
    .line 115
    .line 116
    move-result v12

    .line 117
    mul-int/lit8 v12, v12, 0x5

    .line 118
    .line 119
    invoke-virtual {v0, v5}, Lh6;->p(I)I

    .line 120
    .line 121
    .line 122
    move-result v13

    .line 123
    mul-int/lit8 v13, v13, 0x5

    .line 124
    .line 125
    mul-int/lit8 v14, v2, 0x5

    .line 126
    .line 127
    add-int/2addr v14, v12

    .line 128
    invoke-static {v11, v11, v13, v12, v14}, Li;->n([I[IIII)V

    .line 129
    .line 130
    .line 131
    if-lez v10, :cond_2

    .line 132
    .line 133
    iget-object v12, v0, Lh6;->c:[Ljava/lang/Object;

    .line 134
    .line 135
    add-int v13, v7, v10

    .line 136
    .line 137
    invoke-virtual {v0, v13}, Lh6;->g(I)I

    .line 138
    .line 139
    .line 140
    move-result v13

    .line 141
    add-int/2addr v9, v10

    .line 142
    invoke-virtual {v0, v9}, Lh6;->g(I)I

    .line 143
    .line 144
    .line 145
    move-result v9

    .line 146
    invoke-static {v12, v12, v3, v13, v9}, Li;->o([Ljava/lang/Object;[Ljava/lang/Object;III)V

    .line 147
    .line 148
    .line 149
    :cond_2
    add-int/2addr v7, v10

    .line 150
    sub-int v3, v7, v3

    .line 151
    .line 152
    iget v9, v0, Lh6;->k:I

    .line 153
    .line 154
    iget v12, v0, Lh6;->l:I

    .line 155
    .line 156
    iget-object v13, v0, Lh6;->c:[Ljava/lang/Object;

    .line 157
    .line 158
    array-length v13, v13

    .line 159
    iget v14, v0, Lh6;->m:I

    .line 160
    .line 161
    add-int v15, v5, v2

    .line 162
    .line 163
    move v1, v5

    .line 164
    :goto_1
    move-object/from16 p1, v4

    .line 165
    .line 166
    if-ge v1, v15, :cond_4

    .line 167
    .line 168
    invoke-virtual {v0, v1}, Lh6;->p(I)I

    .line 169
    .line 170
    .line 171
    move-result v4

    .line 172
    invoke-virtual {v0, v11, v4}, Lh6;->f([II)I

    .line 173
    .line 174
    .line 175
    move-result v16

    .line 176
    move/from16 p2, v1

    .line 177
    .line 178
    sub-int v1, v16, v3

    .line 179
    .line 180
    move/from16 p4, v3

    .line 181
    .line 182
    if-ge v14, v4, :cond_3

    .line 183
    .line 184
    const/4 v3, 0x0

    .line 185
    goto :goto_2

    .line 186
    :cond_3
    move v3, v9

    .line 187
    :goto_2
    invoke-static {v1, v3, v12, v13}, Lh6;->h(IIII)I

    .line 188
    .line 189
    .line 190
    move-result v1

    .line 191
    iget v3, v0, Lh6;->k:I

    .line 192
    .line 193
    move/from16 v16, v4

    .line 194
    .line 195
    iget v4, v0, Lh6;->l:I

    .line 196
    .line 197
    move/from16 v17, v9

    .line 198
    .line 199
    iget-object v9, v0, Lh6;->c:[Ljava/lang/Object;

    .line 200
    .line 201
    array-length v9, v9

    .line 202
    invoke-static {v1, v3, v4, v9}, Lh6;->h(IIII)I

    .line 203
    .line 204
    .line 205
    move-result v1

    .line 206
    mul-int/lit8 v4, v16, 0x5

    .line 207
    .line 208
    add-int/lit8 v4, v4, 0x4

    .line 209
    .line 210
    aput v1, v11, v4

    .line 211
    .line 212
    add-int/lit8 v1, p2, 0x1

    .line 213
    .line 214
    move-object/from16 v4, p1

    .line 215
    .line 216
    move/from16 v3, p4

    .line 217
    .line 218
    move/from16 v9, v17

    .line 219
    .line 220
    goto :goto_1

    .line 221
    :cond_4
    add-int v1, v8, v2

    .line 222
    .line 223
    invoke-virtual {v0}, Lh6;->o()I

    .line 224
    .line 225
    .line 226
    move-result v3

    .line 227
    iget-object v4, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 228
    .line 229
    invoke-static {v4, v8, v3}, Lf;->j(Ljava/util/ArrayList;II)I

    .line 230
    .line 231
    .line 232
    move-result v4

    .line 233
    new-instance v9, Ljava/util/ArrayList;

    .line 234
    .line 235
    invoke-direct {v9}, Ljava/util/ArrayList;-><init>()V

    .line 236
    .line 237
    .line 238
    if-ltz v4, :cond_5

    .line 239
    .line 240
    :goto_3
    iget-object v11, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 241
    .line 242
    invoke-virtual {v11}, Ljava/util/ArrayList;->size()I

    .line 243
    .line 244
    .line 245
    move-result v11

    .line 246
    if-ge v4, v11, :cond_5

    .line 247
    .line 248
    iget-object v11, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 249
    .line 250
    invoke-virtual {v11, v4}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 251
    .line 252
    .line 253
    move-result-object v11

    .line 254
    check-cast v11, Le;

    .line 255
    .line 256
    invoke-virtual {v0, v11}, Lh6;->c(Le;)I

    .line 257
    .line 258
    .line 259
    move-result v12

    .line 260
    if-lt v12, v8, :cond_5

    .line 261
    .line 262
    if-ge v12, v1, :cond_5

    .line 263
    .line 264
    invoke-virtual {v9, v11}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 265
    .line 266
    .line 267
    iget-object v11, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 268
    .line 269
    invoke-virtual {v11, v4}, Ljava/util/ArrayList;->remove(I)Ljava/lang/Object;

    .line 270
    .line 271
    .line 272
    goto :goto_3

    .line 273
    :cond_5
    sub-int v1, v5, v8

    .line 274
    .line 275
    invoke-virtual {v9}, Ljava/util/ArrayList;->size()I

    .line 276
    .line 277
    .line 278
    move-result v4

    .line 279
    const/4 v11, 0x0

    .line 280
    :goto_4
    if-ge v11, v4, :cond_7

    .line 281
    .line 282
    invoke-virtual {v9, v11}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 283
    .line 284
    .line 285
    move-result-object v12

    .line 286
    check-cast v12, Le;

    .line 287
    .line 288
    invoke-virtual {v0, v12}, Lh6;->c(Le;)I

    .line 289
    .line 290
    .line 291
    move-result v13

    .line 292
    add-int/2addr v13, v1

    .line 293
    iget v14, v0, Lh6;->g:I

    .line 294
    .line 295
    if-lt v13, v14, :cond_6

    .line 296
    .line 297
    sub-int v14, v3, v13

    .line 298
    .line 299
    neg-int v14, v14

    .line 300
    iput v14, v12, Le;->a:I

    .line 301
    .line 302
    goto :goto_5

    .line 303
    :cond_6
    iput v13, v12, Le;->a:I

    .line 304
    .line 305
    :goto_5
    iget-object v14, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 306
    .line 307
    invoke-static {v14, v13, v3}, Lf;->j(Ljava/util/ArrayList;II)I

    .line 308
    .line 309
    .line 310
    move-result v13

    .line 311
    iget-object v14, v0, Lh6;->d:Ljava/util/ArrayList;

    .line 312
    .line 313
    invoke-virtual {v14, v13, v12}, Ljava/util/ArrayList;->add(ILjava/lang/Object;)V

    .line 314
    .line 315
    .line 316
    add-int/lit8 v11, v11, 0x1

    .line 317
    .line 318
    goto :goto_4

    .line 319
    :cond_7
    invoke-virtual {v0, v8, v2}, Lh6;->A(II)Z

    .line 320
    .line 321
    .line 322
    move-result v1

    .line 323
    if-nez v1, :cond_9

    .line 324
    .line 325
    iget v1, v0, Lh6;->u:I

    .line 326
    .line 327
    invoke-virtual {v0, v6, v1, v5}, Lh6;->l(III)V

    .line 328
    .line 329
    .line 330
    if-lez v10, :cond_8

    .line 331
    .line 332
    add-int/lit8 v8, v8, -0x1

    .line 333
    .line 334
    invoke-virtual {v0, v7, v10, v8}, Lh6;->B(III)V

    .line 335
    .line 336
    .line 337
    :cond_8
    return-void

    .line 338
    :cond_9
    const-string v0, "Unexpectedly removed anchors"

    .line 339
    .line 340
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    .line 341
    .line 342
    .line 343
    throw p1

    .line 344
    :cond_a
    move-object/from16 p1, v4

    .line 345
    .line 346
    invoke-static {v3}, Lm2;->b(Ljava/lang/String;)V

    .line 347
    .line 348
    .line 349
    throw p1

    .line 350
    :cond_b
    move-object/from16 p1, v4

    .line 351
    .line 352
    const-string v0, "Cannot move a group while inserting"

    .line 353
    .line 354
    invoke-static {v0}, Lm2;->b(Ljava/lang/String;)V

    .line 355
    .line 356
    .line 357
    throw p1
.end method

.method public final b(I)Ljava/lang/String;
    .registers 2

    .line 1
    if-nez p1, :cond_0

    .line 2
    .line 3
    const-string p0, "offset"

    .line 4
    .line 5
    return-object p0

    .line 6
    :cond_0
    invoke-super {p0, p1}, Lx4;->b(I)Ljava/lang/String;

    .line 7
    .line 8
    .line 9
    move-result-object p0

    .line 10
    return-object p0
.end method
