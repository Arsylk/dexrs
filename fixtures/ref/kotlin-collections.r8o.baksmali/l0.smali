.class public final Ll0;
.super Ljava/lang/Object;
.source "r8-map-id-10151859955b8e2b978276bdf59e0d2629aeda561c94ff16f8ebf0e8acba6381"

# interfaces
.implements Ljava/io/Serializable;


# instance fields
.field public final a:Lk0;

.field public b:Ljava/lang/Object;

.field public c:Ljava/util/Iterator;

.field public d:I

.field public e:I

.field public f:B

.field public synthetic g:Lk0;

.field public final synthetic h:B

.field public final synthetic i:B

.field public final synthetic j:Ljava/util/Iterator;

.field public final synthetic k:Z


# direct methods
.method public constructor <init>(IILjava/util/Iterator;ZLk0;)V
    .registers 6

    iput-byte p1, p0, Ll0;->h:B

    iput-byte p2, p0, Ll0;->i:B

    iput-object p3, p0, Ll0;->j:Ljava/util/Iterator;

    iput-boolean p4, p0, Ll0;->k:Z

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    iput-object p5, p0, Ll0;->a:Lk0;

    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 21

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget-object v1, v0, Ll0;->g:Lk0;

    .line 4
    .line 5
    iget-byte v2, v0, Ll0;->f:B

    .line 6
    .line 7
    iget-boolean v3, v0, Ll0;->k:Z

    .line 8
    .line 9
    const/4 v4, 0x5

    .line 10
    const/4 v5, 0x4

    .line 11
    const/4 v6, 0x3

    .line 12
    const/4 v7, 0x2

    .line 13
    iget-byte v8, v0, Ll0;->i:B

    .line 14
    .line 15
    const/4 v9, 0x1

    .line 16
    iget-byte v10, v0, Ll0;->h:B

    .line 17
    .line 18
    const/4 v11, 0x0

    .line 19
    sget-object v12, Lr;->a:Lr;

    .line 20
    .line 21
    if-eqz v2, :cond_5

    .line 22
    .line 23
    if-eq v2, v9, :cond_4

    .line 24
    .line 25
    if-eq v2, v7, :cond_3

    .line 26
    .line 27
    if-eq v2, v6, :cond_2

    .line 28
    .line 29
    if-eq v2, v5, :cond_1

    .line 30
    .line 31
    if-ne v2, v4, :cond_0

    .line 32
    .line 33
    iget-object v0, v0, Ll0;->b:Ljava/lang/Object;

    .line 34
    .line 35
    check-cast v0, Li0;

    .line 36
    .line 37
    :goto_0
    invoke-static/range {p1 .. p1}, Lg;->c(Ljava/lang/Object;)V

    .line 38
    .line 39
    .line 40
    goto/16 :goto_5

    .line 41
    .line 42
    :cond_0
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 43
    .line 44
    const-string v1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 45
    .line 46
    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 47
    .line 48
    .line 49
    throw v0

    .line 50
    :cond_1
    iget v2, v0, Ll0;->e:I

    .line 51
    .line 52
    iget v3, v0, Ll0;->d:I

    .line 53
    .line 54
    iget-object v6, v0, Ll0;->b:Ljava/lang/Object;

    .line 55
    .line 56
    check-cast v6, Li0;

    .line 57
    .line 58
    invoke-static/range {p1 .. p1}, Lg;->c(Ljava/lang/Object;)V

    .line 59
    .line 60
    .line 61
    invoke-virtual {v6, v8}, Li0;->b(I)V

    .line 62
    .line 63
    .line 64
    goto/16 :goto_4

    .line 65
    .line 66
    :cond_2
    iget v2, v0, Ll0;->e:I

    .line 67
    .line 68
    iget v7, v0, Ll0;->d:I

    .line 69
    .line 70
    iget-object v13, v0, Ll0;->c:Ljava/util/Iterator;

    .line 71
    .line 72
    iget-object v14, v0, Ll0;->b:Ljava/lang/Object;

    .line 73
    .line 74
    check-cast v14, Li0;

    .line 75
    .line 76
    invoke-static/range {p1 .. p1}, Lg;->c(Ljava/lang/Object;)V

    .line 77
    .line 78
    .line 79
    invoke-virtual {v14, v8}, Li0;->b(I)V

    .line 80
    .line 81
    .line 82
    move/from16 v16, v9

    .line 83
    .line 84
    goto/16 :goto_2

    .line 85
    .line 86
    :cond_3
    iget-object v0, v0, Ll0;->b:Ljava/lang/Object;

    .line 87
    .line 88
    check-cast v0, Ljava/util/ArrayList;

    .line 89
    .line 90
    goto :goto_0

    .line 91
    :cond_4
    iget v2, v0, Ll0;->e:I

    .line 92
    .line 93
    iget v4, v0, Ll0;->d:I

    .line 94
    .line 95
    iget-object v5, v0, Ll0;->c:Ljava/util/Iterator;

    .line 96
    .line 97
    iget-object v6, v0, Ll0;->b:Ljava/lang/Object;

    .line 98
    .line 99
    check-cast v6, Ljava/util/ArrayList;

    .line 100
    .line 101
    invoke-static/range {p1 .. p1}, Lg;->c(Ljava/lang/Object;)V

    .line 102
    .line 103
    .line 104
    new-instance v6, Ljava/util/ArrayList;

    .line 105
    .line 106
    invoke-direct {v6, v10}, Ljava/util/ArrayList;-><init>(I)V

    .line 107
    .line 108
    .line 109
    move v13, v2

    .line 110
    goto :goto_1

    .line 111
    :cond_5
    invoke-static/range {p1 .. p1}, Lg;->c(Ljava/lang/Object;)V

    .line 112
    .line 113
    .line 114
    const/16 v2, 0x400

    .line 115
    .line 116
    if-gt v10, v2, :cond_6

    .line 117
    .line 118
    move v2, v10

    .line 119
    :cond_6
    sub-int v13, v8, v10

    .line 120
    .line 121
    iget-object v14, v0, Ll0;->j:Ljava/util/Iterator;

    .line 122
    .line 123
    const/4 v15, 0x0

    .line 124
    if-ltz v13, :cond_b

    .line 125
    .line 126
    new-instance v6, Ljava/util/ArrayList;

    .line 127
    .line 128
    invoke-direct {v6, v2}, Ljava/util/ArrayList;-><init>(I)V

    .line 129
    .line 130
    .line 131
    move v4, v2

    .line 132
    move-object v5, v14

    .line 133
    move v2, v15

    .line 134
    :cond_7
    :goto_1
    invoke-interface {v5}, Ljava/util/Iterator;->hasNext()Z

    .line 135
    .line 136
    .line 137
    move-result v8

    .line 138
    if-eqz v8, :cond_9

    .line 139
    .line 140
    invoke-interface {v5}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 141
    .line 142
    .line 143
    move-result-object v8

    .line 144
    if-lez v2, :cond_8

    .line 145
    .line 146
    add-int/lit8 v2, v2, -0x1

    .line 147
    .line 148
    goto :goto_1

    .line 149
    :cond_8
    invoke-virtual {v6, v8}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 150
    .line 151
    .line 152
    invoke-virtual {v6}, Ljava/util/ArrayList;->size()I

    .line 153
    .line 154
    .line 155
    move-result v8

    .line 156
    if-ne v8, v10, :cond_7

    .line 157
    .line 158
    iput-object v1, v0, Ll0;->g:Lk0;

    .line 159
    .line 160
    iput-object v6, v0, Ll0;->b:Ljava/lang/Object;

    .line 161
    .line 162
    iput-object v5, v0, Ll0;->c:Ljava/util/Iterator;

    .line 163
    .line 164
    iput v4, v0, Ll0;->d:I

    .line 165
    .line 166
    iput v13, v0, Ll0;->e:I

    .line 167
    .line 168
    iput-byte v9, v0, Ll0;->f:B

    .line 169
    .line 170
    invoke-virtual {v1, v6, v0}, Lk0;->b(Ljava/lang/Object;Ll0;)V

    .line 171
    .line 172
    .line 173
    return-object v12

    .line 174
    :cond_9
    invoke-interface {v6}, Ljava/util/Collection;->isEmpty()Z

    .line 175
    .line 176
    .line 177
    move-result v2

    .line 178
    if-nez v2, :cond_13

    .line 179
    .line 180
    if-nez v3, :cond_a

    .line 181
    .line 182
    invoke-virtual {v6}, Ljava/util/ArrayList;->size()I

    .line 183
    .line 184
    .line 185
    move-result v2

    .line 186
    if-ne v2, v10, :cond_13

    .line 187
    .line 188
    :cond_a
    iput-object v11, v0, Ll0;->g:Lk0;

    .line 189
    .line 190
    iput-object v11, v0, Ll0;->b:Ljava/lang/Object;

    .line 191
    .line 192
    iput-object v11, v0, Ll0;->c:Ljava/util/Iterator;

    .line 193
    .line 194
    iput v4, v0, Ll0;->d:I

    .line 195
    .line 196
    iput v13, v0, Ll0;->e:I

    .line 197
    .line 198
    iput-byte v7, v0, Ll0;->f:B

    .line 199
    .line 200
    invoke-virtual {v1, v6, v0}, Lk0;->b(Ljava/lang/Object;Ll0;)V

    .line 201
    .line 202
    .line 203
    return-object v12

    .line 204
    :cond_b
    new-instance v7, Li0;

    .line 205
    .line 206
    move/from16 v16, v9

    .line 207
    .line 208
    new-array v9, v2, [Ljava/lang/Object;

    .line 209
    .line 210
    invoke-direct {v7, v9, v15}, Li0;-><init>([Ljava/lang/Object;I)V

    .line 211
    .line 212
    .line 213
    move-object/from16 v18, v7

    .line 214
    .line 215
    move v7, v2

    .line 216
    move v2, v13

    .line 217
    move-object v13, v14

    .line 218
    move-object/from16 v14, v18

    .line 219
    .line 220
    :cond_c
    :goto_2
    iget v9, v14, Li0;->b:I

    .line 221
    .line 222
    iget-object v15, v14, Li0;->a:[Ljava/lang/Object;

    .line 223
    .line 224
    invoke-interface {v13}, Ljava/util/Iterator;->hasNext()Z

    .line 225
    .line 226
    .line 227
    move-result v17

    .line 228
    if-eqz v17, :cond_11

    .line 229
    .line 230
    invoke-interface {v13}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 231
    .line 232
    .line 233
    move-result-object v17

    .line 234
    invoke-virtual {v14}, Li0;->a()I

    .line 235
    .line 236
    .line 237
    move-result v4

    .line 238
    if-eq v4, v9, :cond_10

    .line 239
    .line 240
    iget v4, v14, Li0;->c:I

    .line 241
    .line 242
    iget v5, v14, Li0;->d:I

    .line 243
    .line 244
    add-int/2addr v4, v5

    .line 245
    rem-int/2addr v4, v9

    .line 246
    aput-object v17, v15, v4

    .line 247
    .line 248
    add-int/lit8 v5, v5, 0x1

    .line 249
    .line 250
    iput v5, v14, Li0;->d:I

    .line 251
    .line 252
    invoke-virtual {v14}, Li0;->a()I

    .line 253
    .line 254
    .line 255
    move-result v4

    .line 256
    if-ne v4, v9, :cond_c

    .line 257
    .line 258
    iget v4, v14, Li0;->d:I

    .line 259
    .line 260
    if-ge v4, v10, :cond_f

    .line 261
    .line 262
    shr-int/lit8 v4, v9, 0x1

    .line 263
    .line 264
    add-int/2addr v9, v4

    .line 265
    add-int/lit8 v9, v9, 0x1

    .line 266
    .line 267
    if-le v9, v10, :cond_d

    .line 268
    .line 269
    move v9, v10

    .line 270
    :cond_d
    iget v4, v14, Li0;->c:I

    .line 271
    .line 272
    if-nez v4, :cond_e

    .line 273
    .line 274
    invoke-static {v15, v9}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 275
    .line 276
    .line 277
    move-result-object v4

    .line 278
    goto :goto_3

    .line 279
    :cond_e
    new-array v4, v9, [Ljava/lang/Object;

    .line 280
    .line 281
    invoke-virtual {v14, v4}, Li0;->toArray([Ljava/lang/Object;)[Ljava/lang/Object;

    .line 282
    .line 283
    .line 284
    move-result-object v4

    .line 285
    :goto_3
    new-instance v5, Li0;

    .line 286
    .line 287
    iget v9, v14, Li0;->d:I

    .line 288
    .line 289
    invoke-direct {v5, v4, v9}, Li0;-><init>([Ljava/lang/Object;I)V

    .line 290
    .line 291
    .line 292
    move-object v14, v5

    .line 293
    goto :goto_2

    .line 294
    :cond_f
    new-instance v3, Ljava/util/ArrayList;

    .line 295
    .line 296
    invoke-direct {v3, v14}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V

    .line 297
    .line 298
    .line 299
    iput-object v1, v0, Ll0;->g:Lk0;

    .line 300
    .line 301
    iput-object v14, v0, Ll0;->b:Ljava/lang/Object;

    .line 302
    .line 303
    iput-object v13, v0, Ll0;->c:Ljava/util/Iterator;

    .line 304
    .line 305
    iput v7, v0, Ll0;->d:I

    .line 306
    .line 307
    iput v2, v0, Ll0;->e:I

    .line 308
    .line 309
    iput-byte v6, v0, Ll0;->f:B

    .line 310
    .line 311
    invoke-virtual {v1, v3, v0}, Lk0;->b(Ljava/lang/Object;Ll0;)V

    .line 312
    .line 313
    .line 314
    return-object v12

    .line 315
    :cond_10
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 316
    .line 317
    const-string v1, "ring buffer is full"

    .line 318
    .line 319
    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 320
    .line 321
    .line 322
    throw v0

    .line 323
    :cond_11
    if-eqz v3, :cond_13

    .line 324
    .line 325
    move v3, v7

    .line 326
    move-object v6, v14

    .line 327
    :goto_4
    iget v4, v6, Li0;->d:I

    .line 328
    .line 329
    if-le v4, v8, :cond_12

    .line 330
    .line 331
    new-instance v4, Ljava/util/ArrayList;

    .line 332
    .line 333
    invoke-direct {v4, v6}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V

    .line 334
    .line 335
    .line 336
    iput-object v1, v0, Ll0;->g:Lk0;

    .line 337
    .line 338
    iput-object v6, v0, Ll0;->b:Ljava/lang/Object;

    .line 339
    .line 340
    iput-object v11, v0, Ll0;->c:Ljava/util/Iterator;

    .line 341
    .line 342
    iput v3, v0, Ll0;->d:I

    .line 343
    .line 344
    iput v2, v0, Ll0;->e:I

    .line 345
    .line 346
    const/4 v2, 0x4

    .line 347
    iput-byte v2, v0, Ll0;->f:B

    .line 348
    .line 349
    invoke-virtual {v1, v4, v0}, Lk0;->b(Ljava/lang/Object;Ll0;)V

    .line 350
    .line 351
    .line 352
    return-object v12

    .line 353
    :cond_12
    invoke-virtual {v6}, Ld;->isEmpty()Z

    .line 354
    .line 355
    .line 356
    move-result v4

    .line 357
    if-nez v4, :cond_13

    .line 358
    .line 359
    iput-object v11, v0, Ll0;->g:Lk0;

    .line 360
    .line 361
    iput-object v11, v0, Ll0;->b:Ljava/lang/Object;

    .line 362
    .line 363
    iput-object v11, v0, Ll0;->c:Ljava/util/Iterator;

    .line 364
    .line 365
    iput v3, v0, Ll0;->d:I

    .line 366
    .line 367
    iput v2, v0, Ll0;->e:I

    .line 368
    .line 369
    const/4 v2, 0x5

    .line 370
    iput-byte v2, v0, Ll0;->f:B

    .line 371
    .line 372
    invoke-virtual {v1, v6, v0}, Lk0;->b(Ljava/lang/Object;Ll0;)V

    .line 373
    .line 374
    .line 375
    return-object v12

    .line 376
    :cond_13
    :goto_5
    sget-object v0, Lp0;->a:Lp0;

    .line 377
    .line 378
    return-object v0
.end method

.method public final b()Ljava/lang/String;
    .registers 10

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    const-string v1, "Continuation at "

    .line 4
    .line 5
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 6
    .line 7
    .line 8
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 9
    .line 10
    .line 11
    move-result-object v1

    .line 12
    const-class v2, Ls;

    .line 13
    .line 14
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getAnnotation(Ljava/lang/Class;)Ljava/lang/annotation/Annotation;

    .line 15
    .line 16
    .line 17
    move-result-object v1

    .line 18
    check-cast v1, Ls;

    .line 19
    .line 20
    const/4 v2, 0x0

    .line 21
    if-eqz v1, :cond_7

    .line 22
    .line 23
    invoke-interface {v1}, Ls;->v()I

    .line 24
    .line 25
    .line 26
    move-result v3

    .line 27
    const/4 v4, 0x1

    .line 28
    if-lt v3, v4, :cond_7

    .line 29
    .line 30
    const/4 v3, -0x1

    .line 31
    :try_start_0
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 32
    .line 33
    .line 34
    move-result-object v5

    .line 35
    const-string v6, "label"

    .line 36
    .line 37
    invoke-virtual {v5, v6}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 38
    .line 39
    .line 40
    move-result-object v5

    .line 41
    invoke-virtual {v5, v4}, Ljava/lang/reflect/AccessibleObject;->setAccessible(Z)V

    .line 42
    .line 43
    .line 44
    invoke-virtual {v5, p0}, Ljava/lang/reflect/Field;->get(Ljava/lang/Object;)Ljava/lang/Object;

    .line 45
    .line 46
    .line 47
    move-result-object v5

    .line 48
    instance-of v6, v5, Ljava/lang/Integer;

    .line 49
    .line 50
    if-eqz v6, :cond_0

    .line 51
    .line 52
    check-cast v5, Ljava/lang/Integer;

    .line 53
    .line 54
    goto :goto_0

    .line 55
    :cond_0
    move-object v5, v2

    .line 56
    :goto_0
    if-eqz v5, :cond_1

    .line 57
    .line 58
    invoke-virtual {v5}, Ljava/lang/Integer;->intValue()I

    .line 59
    .line 60
    .line 61
    move-result v5
    :try_end_0
    .catch Ljava/lang/Exception; {:try_start_0 .. :try_end_0} :catch_0

    .line 62
    goto :goto_1

    .line 63
    :cond_1
    const/4 v5, 0x0

    .line 64
    :goto_1
    sub-int/2addr v5, v4

    .line 65
    goto :goto_2

    .line 66
    :catch_0
    move v5, v3

    .line 67
    :goto_2
    if-ltz v5, :cond_2

    .line 68
    .line 69
    invoke-interface {v1}, Ls;->l()[I

    .line 70
    .line 71
    .line 72
    move-result-object v3

    .line 73
    aget v3, v3, v5

    .line 74
    .line 75
    :cond_2
    sget-object v4, Lg;->b:Ld0;

    .line 76
    .line 77
    sget-object v5, Lg;->c:Ld0;

    .line 78
    .line 79
    if-nez v5, :cond_3

    .line 80
    .line 81
    :try_start_1
    const-class v5, Ljava/lang/Class;

    .line 82
    .line 83
    const-string v6, "getModule"

    .line 84
    .line 85
    invoke-virtual {v5, v6, v2}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    .line 86
    .line 87
    .line 88
    move-result-object v5

    .line 89
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 90
    .line 91
    .line 92
    move-result-object v6

    .line 93
    invoke-virtual {v6}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;

    .line 94
    .line 95
    .line 96
    move-result-object v6

    .line 97
    const-string v7, "java.lang.Module"

    .line 98
    .line 99
    invoke-virtual {v6, v7}, Ljava/lang/ClassLoader;->loadClass(Ljava/lang/String;)Ljava/lang/Class;

    .line 100
    .line 101
    .line 102
    move-result-object v6

    .line 103
    const-string v7, "getDescriptor"

    .line 104
    .line 105
    invoke-virtual {v6, v7, v2}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    .line 106
    .line 107
    .line 108
    move-result-object v6

    .line 109
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 110
    .line 111
    .line 112
    move-result-object v7

    .line 113
    invoke-virtual {v7}, Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;

    .line 114
    .line 115
    .line 116
    move-result-object v7

    .line 117
    const-string v8, "java.lang.module.ModuleDescriptor"

    .line 118
    .line 119
    invoke-virtual {v7, v8}, Ljava/lang/ClassLoader;->loadClass(Ljava/lang/String;)Ljava/lang/Class;

    .line 120
    .line 121
    .line 122
    move-result-object v7

    .line 123
    const-string v8, "name"

    .line 124
    .line 125
    invoke-virtual {v7, v8, v2}, Ljava/lang/Class;->getDeclaredMethod(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;

    .line 126
    .line 127
    .line 128
    move-result-object v7

    .line 129
    new-instance v8, Ld0;

    .line 130
    .line 131
    invoke-direct {v8, v5, v6, v7}, Ld0;-><init>(Ljava/lang/reflect/Method;Ljava/lang/reflect/Method;Ljava/lang/reflect/Method;)V

    .line 132
    .line 133
    .line 134
    sput-object v8, Lg;->c:Ld0;
    :try_end_1
    .catch Ljava/lang/Exception; {:try_start_1 .. :try_end_1} :catch_1

    .line 135
    .line 136
    move-object v5, v8

    .line 137
    goto :goto_3

    .line 138
    :catch_1
    sput-object v4, Lg;->c:Ld0;

    .line 139
    .line 140
    move-object v5, v4

    .line 141
    :cond_3
    :goto_3
    if-eq v5, v4, :cond_5

    .line 142
    .line 143
    iget-object v4, v5, Ld0;->a:Ljava/lang/reflect/Method;

    .line 144
    .line 145
    if-eqz v4, :cond_5

    .line 146
    .line 147
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 148
    .line 149
    .line 150
    move-result-object v6

    .line 151
    invoke-virtual {v4, v6, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    .line 152
    .line 153
    .line 154
    move-result-object v4

    .line 155
    if-eqz v4, :cond_5

    .line 156
    .line 157
    iget-object v6, v5, Ld0;->b:Ljava/lang/reflect/Method;

    .line 158
    .line 159
    if-eqz v6, :cond_5

    .line 160
    .line 161
    invoke-virtual {v6, v4, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    .line 162
    .line 163
    .line 164
    move-result-object v4

    .line 165
    if-eqz v4, :cond_5

    .line 166
    .line 167
    iget-object v5, v5, Ld0;->c:Ljava/lang/reflect/Method;

    .line 168
    .line 169
    if-eqz v5, :cond_4

    .line 170
    .line 171
    invoke-virtual {v5, v4, v2}, Ljava/lang/reflect/Method;->invoke(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;

    .line 172
    .line 173
    .line 174
    move-result-object v4

    .line 175
    goto :goto_4

    .line 176
    :cond_4
    move-object v4, v2

    .line 177
    :goto_4
    instance-of v5, v4, Ljava/lang/String;

    .line 178
    .line 179
    if-eqz v5, :cond_5

    .line 180
    .line 181
    move-object v2, v4

    .line 182
    check-cast v2, Ljava/lang/String;

    .line 183
    .line 184
    :cond_5
    if-nez v2, :cond_6

    .line 185
    .line 186
    invoke-interface {v1}, Ls;->c()Ljava/lang/String;

    .line 187
    .line 188
    .line 189
    move-result-object v2

    .line 190
    goto :goto_5

    .line 191
    :cond_6
    new-instance v4, Ljava/lang/StringBuilder;

    .line 192
    .line 193
    invoke-direct {v4, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 194
    .line 195
    .line 196
    const/16 v2, 0x2f

    .line 197
    .line 198
    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 199
    .line 200
    .line 201
    invoke-interface {v1}, Ls;->c()Ljava/lang/String;

    .line 202
    .line 203
    .line 204
    move-result-object v2

    .line 205
    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 206
    .line 207
    .line 208
    invoke-virtual {v4}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 209
    .line 210
    .line 211
    move-result-object v2

    .line 212
    :goto_5
    new-instance v4, Ljava/lang/StackTraceElement;

    .line 213
    .line 214
    invoke-interface {v1}, Ls;->m()Ljava/lang/String;

    .line 215
    .line 216
    .line 217
    move-result-object v5

    .line 218
    invoke-interface {v1}, Ls;->f()Ljava/lang/String;

    .line 219
    .line 220
    .line 221
    move-result-object v1

    .line 222
    invoke-direct {v4, v2, v5, v1, v3}, Ljava/lang/StackTraceElement;-><init>(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)V

    .line 223
    .line 224
    .line 225
    move-object v2, v4

    .line 226
    :cond_7
    if-nez v2, :cond_8

    .line 227
    .line 228
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 229
    .line 230
    .line 231
    move-result-object p0

    .line 232
    invoke-virtual {p0}, Ljava/lang/Class;->getName()Ljava/lang/String;

    .line 233
    .line 234
    .line 235
    move-result-object v2

    .line 236
    :cond_8
    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 237
    .line 238
    .line 239
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 240
    .line 241
    .line 242
    move-result-object p0

    .line 243
    return-object p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 1

    .line 1
    invoke-virtual {p0}, Ll0;->b()Ljava/lang/String;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    return-object p0
.end method
