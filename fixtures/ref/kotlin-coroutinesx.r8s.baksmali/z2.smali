.class public final Lz2;
.super Ln8;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lg5;


# instance fields
.field public e:Ljava/util/List;

.field public f:Ljava/lang/String;

.field public g:Ljava/lang/String;

.field public h:Ljava/lang/String;

.field public i:Ljava/lang/String;

.field public j:Ljava/lang/String;

.field public k:I

.field public l:I

.field public m:I

.field public n:I

.field public o:B

.field public synthetic p:Ljava/lang/Object;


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
    invoke-virtual {p0, p2, p1}, Lz2;->e(Lf1;Ljava/lang/Object;)Lf1;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p0, Lz2;

    .line 10
    .line 11
    sget-object p1, Lc9;->a:Lc9;

    .line 12
    .line 13
    invoke-virtual {p0, p1}, Lz2;->h(Ljava/lang/Object;)Ljava/lang/Object;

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
    new-instance p0, Lz2;

    .line 2
    .line 3
    invoke-direct {p0, p1}, Lg1;-><init>(Lf1;)V

    .line 4
    .line 5
    .line 6
    iput-object p2, p0, Lz2;->p:Ljava/lang/Object;

    .line 7
    .line 8
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 4
    .line 5
    check-cast v1, Lw1;

    .line 6
    .line 7
    iget-byte v2, v0, Lz2;->o:B

    .line 8
    .line 9
    const/4 v3, 0x0

    .line 10
    const/4 v4, 0x5

    .line 11
    const/4 v5, 0x1

    .line 12
    const/4 v6, 0x4

    .line 13
    sget-object v7, Lx1;->b:Lx1;

    .line 14
    .line 15
    packed-switch v2, :pswitch_data_0

    .line 16
    .line 17
    .line 18
    const-string v0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 19
    .line 20
    invoke-static {v0}, Lq;->a(Ljava/lang/String;)V

    .line 21
    .line 22
    .line 23
    return-object v3

    .line 24
    :pswitch_0
    iget v1, v0, Lz2;->n:I

    .line 25
    .line 26
    iget v2, v0, Lz2;->m:I

    .line 27
    .line 28
    iget v3, v0, Lz2;->l:I

    .line 29
    .line 30
    iget v4, v0, Lz2;->k:I

    .line 31
    .line 32
    iget-object v6, v0, Lz2;->j:Ljava/lang/String;

    .line 33
    .line 34
    iget-object v7, v0, Lz2;->i:Ljava/lang/String;

    .line 35
    .line 36
    iget-object v8, v0, Lz2;->h:Ljava/lang/String;

    .line 37
    .line 38
    iget-object v9, v0, Lz2;->g:Ljava/lang/String;

    .line 39
    .line 40
    iget-object v10, v0, Lz2;->f:Ljava/lang/String;

    .line 41
    .line 42
    iget-object v0, v0, Lz2;->e:Ljava/util/List;

    .line 43
    .line 44
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 45
    .line 46
    .line 47
    goto/16 :goto_9

    .line 48
    .line 49
    :pswitch_1
    iget v2, v0, Lz2;->n:I

    .line 50
    .line 51
    iget v4, v0, Lz2;->m:I

    .line 52
    .line 53
    iget v6, v0, Lz2;->l:I

    .line 54
    .line 55
    iget v8, v0, Lz2;->k:I

    .line 56
    .line 57
    iget-object v9, v0, Lz2;->i:Ljava/lang/String;

    .line 58
    .line 59
    iget-object v10, v0, Lz2;->h:Ljava/lang/String;

    .line 60
    .line 61
    iget-object v11, v0, Lz2;->g:Ljava/lang/String;

    .line 62
    .line 63
    iget-object v12, v0, Lz2;->f:Ljava/lang/String;

    .line 64
    .line 65
    iget-object v13, v0, Lz2;->e:Ljava/util/List;

    .line 66
    .line 67
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 68
    .line 69
    .line 70
    move-object v14, v13

    .line 71
    move-object v13, v12

    .line 72
    move-object v12, v14

    .line 73
    move-object/from16 v14, p1

    .line 74
    .line 75
    goto/16 :goto_8

    .line 76
    .line 77
    :pswitch_2
    iget v2, v0, Lz2;->m:I

    .line 78
    .line 79
    iget v4, v0, Lz2;->l:I

    .line 80
    .line 81
    iget v6, v0, Lz2;->k:I

    .line 82
    .line 83
    iget-object v8, v0, Lz2;->i:Ljava/lang/String;

    .line 84
    .line 85
    iget-object v9, v0, Lz2;->h:Ljava/lang/String;

    .line 86
    .line 87
    iget-object v10, v0, Lz2;->g:Ljava/lang/String;

    .line 88
    .line 89
    iget-object v11, v0, Lz2;->f:Ljava/lang/String;

    .line 90
    .line 91
    iget-object v12, v0, Lz2;->e:Ljava/util/List;

    .line 92
    .line 93
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 94
    .line 95
    .line 96
    move-object v13, v8

    .line 97
    move v8, v6

    .line 98
    move v6, v4

    .line 99
    move-object/from16 v4, p1

    .line 100
    .line 101
    goto/16 :goto_7

    .line 102
    .line 103
    :pswitch_3
    iget v2, v0, Lz2;->m:I

    .line 104
    .line 105
    iget v6, v0, Lz2;->l:I

    .line 106
    .line 107
    iget v8, v0, Lz2;->k:I

    .line 108
    .line 109
    iget-object v9, v0, Lz2;->h:Ljava/lang/String;

    .line 110
    .line 111
    iget-object v10, v0, Lz2;->g:Ljava/lang/String;

    .line 112
    .line 113
    iget-object v11, v0, Lz2;->f:Ljava/lang/String;

    .line 114
    .line 115
    iget-object v12, v0, Lz2;->e:Ljava/util/List;

    .line 116
    .line 117
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 118
    .line 119
    .line 120
    move-object/from16 v13, p1

    .line 121
    .line 122
    goto/16 :goto_6

    .line 123
    .line 124
    :pswitch_4
    iget v2, v0, Lz2;->m:I

    .line 125
    .line 126
    iget v6, v0, Lz2;->l:I

    .line 127
    .line 128
    iget v8, v0, Lz2;->k:I

    .line 129
    .line 130
    iget-object v9, v0, Lz2;->g:Ljava/lang/String;

    .line 131
    .line 132
    iget-object v10, v0, Lz2;->f:Ljava/lang/String;

    .line 133
    .line 134
    iget-object v11, v0, Lz2;->e:Ljava/util/List;

    .line 135
    .line 136
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 137
    .line 138
    .line 139
    move-object/from16 v12, p1

    .line 140
    .line 141
    goto/16 :goto_5

    .line 142
    .line 143
    :pswitch_5
    iget v2, v0, Lz2;->m:I

    .line 144
    .line 145
    iget v6, v0, Lz2;->l:I

    .line 146
    .line 147
    iget v8, v0, Lz2;->k:I

    .line 148
    .line 149
    iget-object v9, v0, Lz2;->f:Ljava/lang/String;

    .line 150
    .line 151
    iget-object v10, v0, Lz2;->e:Ljava/util/List;

    .line 152
    .line 153
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 154
    .line 155
    .line 156
    move-object v11, v10

    .line 157
    move-object v10, v9

    .line 158
    move-object v9, v11

    .line 159
    move-object/from16 v11, p1

    .line 160
    .line 161
    goto/16 :goto_4

    .line 162
    .line 163
    :pswitch_6
    iget v2, v0, Lz2;->m:I

    .line 164
    .line 165
    iget v6, v0, Lz2;->l:I

    .line 166
    .line 167
    iget v8, v0, Lz2;->k:I

    .line 168
    .line 169
    iget-object v9, v0, Lz2;->e:Ljava/util/List;

    .line 170
    .line 171
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 172
    .line 173
    .line 174
    move-object v10, v9

    .line 175
    move v9, v8

    .line 176
    move v8, v6

    .line 177
    move-object/from16 v6, p1

    .line 178
    .line 179
    goto/16 :goto_3

    .line 180
    .line 181
    :pswitch_7
    iget v2, v0, Lz2;->l:I

    .line 182
    .line 183
    iget v8, v0, Lz2;->k:I

    .line 184
    .line 185
    iget-object v9, v0, Lz2;->e:Ljava/util/List;

    .line 186
    .line 187
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 188
    .line 189
    .line 190
    move-object/from16 v10, p1

    .line 191
    .line 192
    goto :goto_2

    .line 193
    :pswitch_8
    iget v2, v0, Lz2;->k:I

    .line 194
    .line 195
    iget-object v8, v0, Lz2;->e:Ljava/util/List;

    .line 196
    .line 197
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 198
    .line 199
    .line 200
    move-object/from16 v9, p1

    .line 201
    .line 202
    goto :goto_1

    .line 203
    :pswitch_9
    iget-object v2, v0, Lz2;->e:Ljava/util/List;

    .line 204
    .line 205
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 206
    .line 207
    .line 208
    move-object/from16 v8, p1

    .line 209
    .line 210
    goto :goto_0

    .line 211
    :pswitch_a
    invoke-static/range {p1 .. p1}, Lw5;->o(Ljava/lang/Object;)V

    .line 212
    .line 213
    .line 214
    new-instance v2, Ljava/util/ArrayList;

    .line 215
    .line 216
    invoke-direct {v2}, Ljava/util/ArrayList;-><init>()V

    .line 217
    .line 218
    .line 219
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 220
    .line 221
    iput-object v2, v0, Lz2;->e:Ljava/util/List;

    .line 222
    .line 223
    iput-byte v5, v0, Lz2;->o:B

    .line 224
    .line 225
    invoke-static {v6, v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->countDown(ILf1;)Ljava/lang/Object;

    .line 226
    .line 227
    .line 228
    move-result-object v8

    .line 229
    if-eq v8, v7, :cond_0

    .line 230
    .line 231
    :goto_0
    check-cast v8, Ljava/lang/Number;

    .line 232
    .line 233
    invoke-virtual {v8}, Ljava/lang/Number;->intValue()I

    .line 234
    .line 235
    .line 236
    move-result v8

    .line 237
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 238
    .line 239
    iput-object v2, v0, Lz2;->e:Ljava/util/List;

    .line 240
    .line 241
    iput v8, v0, Lz2;->k:I

    .line 242
    .line 243
    const/4 v9, 0x2

    .line 244
    iput-byte v9, v0, Lz2;->o:B

    .line 245
    .line 246
    invoke-static {v2, v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->launches(Ljava/util/List;Lf1;)Ljava/lang/Object;

    .line 247
    .line 248
    .line 249
    move-result-object v9

    .line 250
    if-eq v9, v7, :cond_0

    .line 251
    .line 252
    move/from16 v16, v8

    .line 253
    .line 254
    move-object v8, v2

    .line 255
    move/from16 v2, v16

    .line 256
    .line 257
    :goto_1
    check-cast v9, Ljava/lang/Number;

    .line 258
    .line 259
    invoke-virtual {v9}, Ljava/lang/Number;->intValue()I

    .line 260
    .line 261
    .line 262
    move-result v9

    .line 263
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 264
    .line 265
    iput-object v8, v0, Lz2;->e:Ljava/util/List;

    .line 266
    .line 267
    iput v2, v0, Lz2;->k:I

    .line 268
    .line 269
    iput v9, v0, Lz2;->l:I

    .line 270
    .line 271
    const/4 v10, 0x3

    .line 272
    iput-byte v10, v0, Lz2;->o:B

    .line 273
    .line 274
    invoke-static {v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->asyncs(Lf1;)Ljava/lang/Object;

    .line 275
    .line 276
    .line 277
    move-result-object v10

    .line 278
    if-eq v10, v7, :cond_0

    .line 279
    .line 280
    move-object/from16 v16, v8

    .line 281
    .line 282
    move v8, v2

    .line 283
    move v2, v9

    .line 284
    move-object/from16 v9, v16

    .line 285
    .line 286
    :goto_2
    check-cast v10, Ljava/lang/Number;

    .line 287
    .line 288
    invoke-virtual {v10}, Ljava/lang/Number;->intValue()I

    .line 289
    .line 290
    .line 291
    move-result v10

    .line 292
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 293
    .line 294
    iput-object v9, v0, Lz2;->e:Ljava/util/List;

    .line 295
    .line 296
    iput v8, v0, Lz2;->k:I

    .line 297
    .line 298
    iput v2, v0, Lz2;->l:I

    .line 299
    .line 300
    iput v10, v0, Lz2;->m:I

    .line 301
    .line 302
    iput-byte v6, v0, Lz2;->o:B

    .line 303
    .line 304
    const/16 v6, 0x15

    .line 305
    .line 306
    invoke-static {v6, v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->switched(ILf1;)Ljava/lang/Object;

    .line 307
    .line 308
    .line 309
    move-result-object v6

    .line 310
    if-eq v6, v7, :cond_0

    .line 311
    .line 312
    move/from16 v16, v8

    .line 313
    .line 314
    move v8, v2

    .line 315
    move v2, v10

    .line 316
    move-object v10, v9

    .line 317
    move/from16 v9, v16

    .line 318
    .line 319
    :goto_3
    check-cast v6, Ljava/lang/String;

    .line 320
    .line 321
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 322
    .line 323
    iput-object v10, v0, Lz2;->e:Ljava/util/List;

    .line 324
    .line 325
    iput-object v6, v0, Lz2;->f:Ljava/lang/String;

    .line 326
    .line 327
    iput v9, v0, Lz2;->k:I

    .line 328
    .line 329
    iput v8, v0, Lz2;->l:I

    .line 330
    .line 331
    iput v2, v0, Lz2;->m:I

    .line 332
    .line 333
    iput-byte v4, v0, Lz2;->o:B

    .line 334
    .line 335
    invoke-static {v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->flows(Lf1;)Ljava/lang/Object;

    .line 336
    .line 337
    .line 338
    move-result-object v11

    .line 339
    if-eq v11, v7, :cond_0

    .line 340
    .line 341
    move-object/from16 v16, v10

    .line 342
    .line 343
    move-object v10, v6

    .line 344
    move v6, v8

    .line 345
    move v8, v9

    .line 346
    move-object/from16 v9, v16

    .line 347
    .line 348
    :goto_4
    check-cast v11, Ljava/lang/String;

    .line 349
    .line 350
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 351
    .line 352
    iput-object v9, v0, Lz2;->e:Ljava/util/List;

    .line 353
    .line 354
    iput-object v10, v0, Lz2;->f:Ljava/lang/String;

    .line 355
    .line 356
    iput-object v11, v0, Lz2;->g:Ljava/lang/String;

    .line 357
    .line 358
    iput v8, v0, Lz2;->k:I

    .line 359
    .line 360
    iput v6, v0, Lz2;->l:I

    .line 361
    .line 362
    iput v2, v0, Lz2;->m:I

    .line 363
    .line 364
    const/4 v12, 0x6

    .line 365
    iput-byte v12, v0, Lz2;->o:B

    .line 366
    .line 367
    invoke-static {v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->stateFlows(Lf1;)Ljava/lang/Object;

    .line 368
    .line 369
    .line 370
    move-result-object v12

    .line 371
    if-eq v12, v7, :cond_0

    .line 372
    .line 373
    move-object/from16 v16, v11

    .line 374
    .line 375
    move-object v11, v9

    .line 376
    move-object/from16 v9, v16

    .line 377
    .line 378
    :goto_5
    check-cast v12, Ljava/lang/String;

    .line 379
    .line 380
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 381
    .line 382
    iput-object v11, v0, Lz2;->e:Ljava/util/List;

    .line 383
    .line 384
    iput-object v10, v0, Lz2;->f:Ljava/lang/String;

    .line 385
    .line 386
    iput-object v9, v0, Lz2;->g:Ljava/lang/String;

    .line 387
    .line 388
    iput-object v12, v0, Lz2;->h:Ljava/lang/String;

    .line 389
    .line 390
    iput v8, v0, Lz2;->k:I

    .line 391
    .line 392
    iput v6, v0, Lz2;->l:I

    .line 393
    .line 394
    iput v2, v0, Lz2;->m:I

    .line 395
    .line 396
    const/4 v13, 0x7

    .line 397
    iput-byte v13, v0, Lz2;->o:B

    .line 398
    .line 399
    invoke-static {v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->channels(Lf1;)Ljava/lang/Object;

    .line 400
    .line 401
    .line 402
    move-result-object v13

    .line 403
    if-eq v13, v7, :cond_0

    .line 404
    .line 405
    move-object/from16 v16, v10

    .line 406
    .line 407
    move-object v10, v9

    .line 408
    move-object v9, v12

    .line 409
    move-object v12, v11

    .line 410
    move-object/from16 v11, v16

    .line 411
    .line 412
    :goto_6
    check-cast v13, Ljava/lang/String;

    .line 413
    .line 414
    new-instance v14, La8;

    .line 415
    .line 416
    invoke-direct {v14}, Ljava/lang/Object;-><init>()V

    .line 417
    .line 418
    .line 419
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 420
    .line 421
    iput-object v12, v0, Lz2;->e:Ljava/util/List;

    .line 422
    .line 423
    iput-object v11, v0, Lz2;->f:Ljava/lang/String;

    .line 424
    .line 425
    iput-object v10, v0, Lz2;->g:Ljava/lang/String;

    .line 426
    .line 427
    iput-object v9, v0, Lz2;->h:Ljava/lang/String;

    .line 428
    .line 429
    iput-object v13, v0, Lz2;->i:Ljava/lang/String;

    .line 430
    .line 431
    iput v8, v0, Lz2;->k:I

    .line 432
    .line 433
    iput v6, v0, Lz2;->l:I

    .line 434
    .line 435
    iput v2, v0, Lz2;->m:I

    .line 436
    .line 437
    const/16 v15, 0x8

    .line 438
    .line 439
    iput-byte v15, v0, Lz2;->o:B

    .line 440
    .line 441
    invoke-static {v14, v4, v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->await(La8;ILf1;)Ljava/lang/Object;

    .line 442
    .line 443
    .line 444
    move-result-object v4

    .line 445
    if-eq v4, v7, :cond_0

    .line 446
    .line 447
    :goto_7
    check-cast v4, Ljava/lang/Number;

    .line 448
    .line 449
    invoke-virtual {v4}, Ljava/lang/Number;->intValue()I

    .line 450
    .line 451
    .line 452
    move-result v4

    .line 453
    iput-object v1, v0, Lz2;->p:Ljava/lang/Object;

    .line 454
    .line 455
    iput-object v12, v0, Lz2;->e:Ljava/util/List;

    .line 456
    .line 457
    iput-object v11, v0, Lz2;->f:Ljava/lang/String;

    .line 458
    .line 459
    iput-object v10, v0, Lz2;->g:Ljava/lang/String;

    .line 460
    .line 461
    iput-object v9, v0, Lz2;->h:Ljava/lang/String;

    .line 462
    .line 463
    iput-object v13, v0, Lz2;->i:Ljava/lang/String;

    .line 464
    .line 465
    iput v8, v0, Lz2;->k:I

    .line 466
    .line 467
    iput v6, v0, Lz2;->l:I

    .line 468
    .line 469
    iput v2, v0, Lz2;->m:I

    .line 470
    .line 471
    iput v4, v0, Lz2;->n:I

    .line 472
    .line 473
    const/16 v14, 0x9

    .line 474
    .line 475
    iput-byte v14, v0, Lz2;->o:B

    .line 476
    .line 477
    invoke-static {v0}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->timeouts(Lf1;)Ljava/lang/Object;

    .line 478
    .line 479
    .line 480
    move-result-object v14

    .line 481
    if-eq v14, v7, :cond_0

    .line 482
    .line 483
    move/from16 v16, v4

    .line 484
    .line 485
    move v4, v2

    .line 486
    move/from16 v2, v16

    .line 487
    .line 488
    move-object/from16 v16, v10

    .line 489
    .line 490
    move-object v10, v9

    .line 491
    move-object v9, v13

    .line 492
    move-object v13, v11

    .line 493
    move-object/from16 v11, v16

    .line 494
    .line 495
    :goto_8
    check-cast v14, Ljava/lang/String;

    .line 496
    .line 497
    const-string v15, "s"

    .line 498
    .line 499
    invoke-static {v1, v12, v15}, Lfx/kotlin/coroutinesx/CoroutinesXKt;->spawn(Lw1;Ljava/util/List;Ljava/lang/String;)Lc6;

    .line 500
    .line 501
    .line 502
    move-result-object v1

    .line 503
    iput-object v3, v0, Lz2;->p:Ljava/lang/Object;

    .line 504
    .line 505
    iput-object v12, v0, Lz2;->e:Ljava/util/List;

    .line 506
    .line 507
    iput-object v13, v0, Lz2;->f:Ljava/lang/String;

    .line 508
    .line 509
    iput-object v11, v0, Lz2;->g:Ljava/lang/String;

    .line 510
    .line 511
    iput-object v10, v0, Lz2;->h:Ljava/lang/String;

    .line 512
    .line 513
    iput-object v9, v0, Lz2;->i:Ljava/lang/String;

    .line 514
    .line 515
    iput-object v14, v0, Lz2;->j:Ljava/lang/String;

    .line 516
    .line 517
    iput v8, v0, Lz2;->k:I

    .line 518
    .line 519
    iput v6, v0, Lz2;->l:I

    .line 520
    .line 521
    iput v4, v0, Lz2;->m:I

    .line 522
    .line 523
    iput v2, v0, Lz2;->n:I

    .line 524
    .line 525
    const/16 v3, 0xa

    .line 526
    .line 527
    iput-byte v3, v0, Lz2;->o:B

    .line 528
    .line 529
    invoke-interface {v1, v0}, Lc6;->e(Ln8;)Ljava/lang/Object;

    .line 530
    .line 531
    .line 532
    move-result-object v0

    .line 533
    if-ne v0, v7, :cond_1

    .line 534
    .line 535
    :cond_0
    return-object v7

    .line 536
    :cond_1
    move v1, v2

    .line 537
    move v2, v4

    .line 538
    move v3, v6

    .line 539
    move v4, v8

    .line 540
    move-object v7, v9

    .line 541
    move-object v8, v10

    .line 542
    move-object v9, v11

    .line 543
    move-object v0, v12

    .line 544
    move-object v10, v13

    .line 545
    move-object v6, v14

    .line 546
    :goto_9
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 547
    .line 548
    .line 549
    invoke-interface {v0}, Ljava/util/Collection;->size()I

    .line 550
    .line 551
    .line 552
    move-result v11

    .line 553
    if-gt v11, v5, :cond_2

    .line 554
    .line 555
    invoke-static {v0}, Lkotlin/collections/a;->u(Ljava/lang/Iterable;)Ljava/util/List;

    .line 556
    .line 557
    .line 558
    move-result-object v0

    .line 559
    goto :goto_a

    .line 560
    :cond_2
    const/4 v11, 0x0

    .line 561
    new-array v11, v11, [Ljava/lang/Comparable;

    .line 562
    .line 563
    invoke-interface {v0, v11}, Ljava/util/Collection;->toArray([Ljava/lang/Object;)[Ljava/lang/Object;

    .line 564
    .line 565
    .line 566
    move-result-object v0

    .line 567
    move-object v11, v0

    .line 568
    check-cast v11, [Ljava/lang/Comparable;

    .line 569
    .line 570
    invoke-virtual {v11}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 571
    .line 572
    .line 573
    array-length v12, v11

    .line 574
    if-le v12, v5, :cond_3

    .line 575
    .line 576
    invoke-static {v11}, Ljava/util/Arrays;->sort([Ljava/lang/Object;)V

    .line 577
    .line 578
    .line 579
    :cond_3
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 580
    .line 581
    .line 582
    invoke-static {v0}, Ljava/util/Arrays;->asList([Ljava/lang/Object;)Ljava/util/List;

    .line 583
    .line 584
    .line 585
    move-result-object v0

    .line 586
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 587
    .line 588
    .line 589
    :goto_a
    new-instance v5, Ljava/lang/StringBuilder;

    .line 590
    .line 591
    invoke-direct {v5}, Ljava/lang/StringBuilder;-><init>()V

    .line 592
    .line 593
    .line 594
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 595
    .line 596
    .line 597
    const-string v4, " "

    .line 598
    .line 599
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 600
    .line 601
    .line 602
    invoke-virtual {v5, v3}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 603
    .line 604
    .line 605
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 606
    .line 607
    .line 608
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 609
    .line 610
    .line 611
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 612
    .line 613
    .line 614
    invoke-virtual {v5, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 615
    .line 616
    .line 617
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 618
    .line 619
    .line 620
    invoke-virtual {v5, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 621
    .line 622
    .line 623
    const-string v0, "\n"

    .line 624
    .line 625
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 626
    .line 627
    .line 628
    invoke-virtual {v5, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 629
    .line 630
    .line 631
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 632
    .line 633
    .line 634
    invoke-virtual {v5, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 635
    .line 636
    .line 637
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 638
    .line 639
    .line 640
    invoke-virtual {v5, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 641
    .line 642
    .line 643
    invoke-virtual {v5, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 644
    .line 645
    .line 646
    invoke-virtual {v5, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 647
    .line 648
    .line 649
    invoke-virtual {v5, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 650
    .line 651
    .line 652
    invoke-virtual {v5, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 653
    .line 654
    .line 655
    invoke-virtual {v5}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 656
    .line 657
    .line 658
    move-result-object v0

    .line 659
    return-object v0

    .line 660
    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_a
        :pswitch_9
        :pswitch_8
        :pswitch_7
        :pswitch_6
        :pswitch_5
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
