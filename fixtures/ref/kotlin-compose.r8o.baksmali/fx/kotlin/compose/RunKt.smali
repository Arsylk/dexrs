.class public final Lfx/kotlin/compose/RunKt;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\n\n\u0000\n\u0002\u0010 \n\u0002\u0010\u000e\u001a\u000c\u0010\u0000\u001a\u0008\u0012\u0004\u0012\u00020\u00020\u0001"
    }
    d2 = {
        "compose",
        "",
        ""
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
.method public static final compose()Ljava/util/List;
    .registers 10
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation

    .line 1
    new-instance v0, Ls5;

    .line 2
    .line 3
    invoke-direct {v0}, Ls5;-><init>()V

    .line 4
    .line 5
    .line 6
    new-instance v1, Lb4;

    .line 7
    .line 8
    invoke-direct {v1}, Lb4;-><init>()V

    .line 9
    .line 10
    .line 11
    new-instance v2, Lb1;

    .line 12
    .line 13
    invoke-direct {v2, v0, v1}, Lb1;-><init>(Ls5;Lb4;)V

    .line 14
    .line 15
    .line 16
    sget-object v1, Lfx/kotlin/compose/ComposableSingletons$RunKt;->INSTANCE:Lfx/kotlin/compose/ComposableSingletons$RunKt;

    .line 17
    .line 18
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 19
    .line 20
    .line 21
    iget-boolean v1, v2, Lb1;->r:Z

    .line 22
    .line 23
    const/4 v3, 0x0

    .line 24
    if-nez v1, :cond_12

    .line 25
    .line 26
    iget-object v1, v2, Lb1;->q:Lx0;

    .line 27
    .line 28
    iget-boolean v1, v1, Lx0;->v:Z

    .line 29
    .line 30
    const/4 v4, 0x0

    .line 31
    const/4 v5, 0x1

    .line 32
    :try_start_0
    new-instance v6, Lr5;

    .line 33
    .line 34
    invoke-direct {v6, v2, v4}, Lr5;-><init>(Lb1;B)V

    .line 35
    .line 36
    .line 37
    new-instance v7, Lr5;

    .line 38
    .line 39
    invoke-direct {v7, v2, v5}, Lr5;-><init>(Lb1;B)V

    .line 40
    .line 41
    .line 42
    invoke-static {}, Lo6;->c()Ly3;

    .line 43
    .line 44
    .line 45
    move-result-object v8

    .line 46
    instance-of v9, v8, Ly3;

    .line 47
    .line 48
    if-nez v9, :cond_0

    .line 49
    .line 50
    move-object v8, v3

    .line 51
    :cond_0
    if-eqz v8, :cond_5

    .line 52
    .line 53
    invoke-virtual {v8, v6, v7}, Ly3;->h(Lr5;Lr5;)Ly3;

    .line 54
    .line 55
    .line 56
    move-result-object v6
    :try_end_0
    .catch Ljava/lang/Exception; {:try_start_0 .. :try_end_0} :catch_2

    .line 57
    if-eqz v6, :cond_5

    .line 58
    .line 59
    :try_start_1
    sget-object v7, Lo6;->a:Lk3;

    .line 60
    .line 61
    invoke-virtual {v7}, Lk3;->a()Ljava/lang/Object;

    .line 62
    .line 63
    .line 64
    move-result-object v8

    .line 65
    check-cast v8, Ly3;

    .line 66
    .line 67
    invoke-virtual {v7, v6}, Lk3;->b(Ljava/lang/Object;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_2

    .line 68
    .line 69
    .line 70
    :try_start_2
    invoke-virtual {v2}, Lb1;->h()V
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 71
    .line 72
    .line 73
    :try_start_3
    invoke-virtual {v7, v8}, Lk3;->b(Ljava/lang/Object;)V
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_2

    .line 74
    .line 75
    .line 76
    :try_start_4
    invoke-static {v6}, Ls5;->a(Ly3;)V
    :try_end_4
    .catch Ljava/lang/Exception; {:try_start_4 .. :try_end_4} :catch_2

    .line 77
    .line 78
    .line 79
    if-nez v1, :cond_1

    .line 80
    .line 81
    invoke-static {}, Lo6;->c()Ly3;

    .line 82
    .line 83
    .line 84
    move-result-object v6

    .line 85
    invoke-virtual {v6}, Ly3;->f()V

    .line 86
    .line 87
    .line 88
    :cond_1
    iget-object v6, v0, Ls5;->b:Ljava/lang/Object;

    .line 89
    .line 90
    monitor-enter v6

    .line 91
    :try_start_5
    iget-object v7, v0, Ls5;->l:Lv6;

    .line 92
    .line 93
    invoke-virtual {v7}, Lv6;->a()Ljava/lang/Object;

    .line 94
    .line 95
    .line 96
    move-result-object v7

    .line 97
    check-cast v7, Lq5;

    .line 98
    .line 99
    sget-object v8, Lq5;->b:Lq5;

    .line 100
    .line 101
    invoke-virtual {v7, v8}, Ljava/lang/Enum;->compareTo(Ljava/lang/Enum;)I

    .line 102
    .line 103
    .line 104
    move-result v7

    .line 105
    if-lez v7, :cond_4

    .line 106
    .line 107
    iget-object v7, v0, Ls5;->d:Ljava/util/List;

    .line 108
    .line 109
    if-nez v7, :cond_3

    .line 110
    .line 111
    iget-object v7, v0, Ls5;->c:Ljava/util/ArrayList;

    .line 112
    .line 113
    invoke-virtual {v7}, Ljava/util/ArrayList;->isEmpty()Z

    .line 114
    .line 115
    .line 116
    move-result v8

    .line 117
    if-eqz v8, :cond_2

    .line 118
    .line 119
    sget-object v7, Lo1;->a:Lo1;

    .line 120
    .line 121
    goto :goto_0

    .line 122
    :cond_2
    new-instance v8, Ljava/util/ArrayList;

    .line 123
    .line 124
    invoke-direct {v8, v7}, Ljava/util/ArrayList;-><init>(Ljava/util/Collection;)V

    .line 125
    .line 126
    .line 127
    move-object v7, v8

    .line 128
    :goto_0
    iput-object v7, v0, Ls5;->d:Ljava/util/List;

    .line 129
    .line 130
    :cond_3
    invoke-interface {v7, v2}, Ljava/util/List;->contains(Ljava/lang/Object;)Z

    .line 131
    .line 132
    .line 133
    move-result v7

    .line 134
    if-nez v7, :cond_4

    .line 135
    .line 136
    iget-object v7, v0, Ls5;->c:Ljava/util/ArrayList;

    .line 137
    .line 138
    invoke-virtual {v7, v2}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 139
    .line 140
    .line 141
    iput-object v3, v0, Ls5;->d:Ljava/util/List;
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_0

    .line 142
    .line 143
    :cond_4
    monitor-exit v6

    .line 144
    :try_start_6
    invoke-virtual {v0, v2}, Ls5;->c(Lb1;)V
    :try_end_6
    .catch Ljava/lang/Exception; {:try_start_6 .. :try_end_6} :catch_1

    .line 145
    .line 146
    .line 147
    :try_start_7
    invoke-virtual {v2}, Lb1;->d()V

    .line 148
    .line 149
    .line 150
    invoke-virtual {v2}, Lb1;->f()V
    :try_end_7
    .catch Ljava/lang/Exception; {:try_start_7 .. :try_end_7} :catch_0

    .line 151
    .line 152
    .line 153
    if-nez v1, :cond_6

    .line 154
    .line 155
    invoke-static {}, Lo6;->c()Ly3;

    .line 156
    .line 157
    .line 158
    move-result-object v1

    .line 159
    invoke-virtual {v1}, Ly3;->f()V

    .line 160
    .line 161
    .line 162
    goto :goto_1

    .line 163
    :catch_0
    move-exception v1

    .line 164
    invoke-virtual {v0, v1, v3}, Ls5;->d(Ljava/lang/Exception;Lb1;)V

    .line 165
    .line 166
    .line 167
    goto :goto_1

    .line 168
    :catch_1
    move-exception v1

    .line 169
    invoke-virtual {v0, v1, v2}, Ls5;->d(Ljava/lang/Exception;Lb1;)V

    .line 170
    .line 171
    .line 172
    goto :goto_1

    .line 173
    :catchall_0
    move-exception v0

    .line 174
    monitor-exit v6

    .line 175
    throw v0

    .line 176
    :catchall_1
    move-exception v1

    .line 177
    :try_start_8
    sget-object v7, Lo6;->a:Lk3;

    .line 178
    .line 179
    invoke-virtual {v7, v8}, Lk3;->b(Ljava/lang/Object;)V

    .line 180
    .line 181
    .line 182
    throw v1
    :try_end_8
    .catchall {:try_start_8 .. :try_end_8} :catchall_2

    .line 183
    :catchall_2
    move-exception v1

    .line 184
    :try_start_9
    invoke-static {v6}, Ls5;->a(Ly3;)V

    .line 185
    .line 186
    .line 187
    throw v1

    .line 188
    :cond_5
    new-instance v1, Ljava/lang/IllegalStateException;

    .line 189
    .line 190
    const-string v6, "Cannot create a mutable snapshot of an read-only snapshot"

    .line 191
    .line 192
    invoke-direct {v1, v6}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 193
    .line 194
    .line 195
    throw v1
    :try_end_9
    .catch Ljava/lang/Exception; {:try_start_9 .. :try_end_9} :catch_2

    .line 196
    :catch_2
    move-exception v1

    .line 197
    invoke-virtual {v0, v1, v2}, Ls5;->d(Ljava/lang/Exception;Lb1;)V

    .line 198
    .line 199
    .line 200
    :cond_6
    :goto_1
    iget-object v1, v2, Lb1;->d:Ljava/lang/Object;

    .line 201
    .line 202
    monitor-enter v1

    .line 203
    :try_start_a
    iget-object v6, v2, Lb1;->q:Lx0;

    .line 204
    .line 205
    iget-boolean v6, v6, Lx0;->v:Z

    .line 206
    .line 207
    if-nez v6, :cond_11

    .line 208
    .line 209
    iget-boolean v6, v2, Lb1;->r:Z

    .line 210
    .line 211
    if-nez v6, :cond_b

    .line 212
    .line 213
    iput-boolean v5, v2, Lb1;->r:Z

    .line 214
    .line 215
    sget-object v6, Lh0;->b:Le0;

    .line 216
    .line 217
    iget-object v6, v2, Lb1;->f:Lf6;

    .line 218
    .line 219
    iget v6, v6, Lf6;->b:I

    .line 220
    .line 221
    if-lez v6, :cond_7

    .line 222
    .line 223
    move v6, v5

    .line 224
    goto :goto_2

    .line 225
    :cond_7
    move v6, v4

    .line 226
    :goto_2
    if-nez v6, :cond_8

    .line 227
    .line 228
    iget-object v7, v2, Lb1;->e:Lw3;

    .line 229
    .line 230
    iget-object v7, v7, Lw3;->a:Lx3;

    .line 231
    .line 232
    invoke-virtual {v7}, Lx3;->g()Z

    .line 233
    .line 234
    .line 235
    move-result v7

    .line 236
    if-nez v7, :cond_a

    .line 237
    .line 238
    :cond_8
    new-instance v7, La1;

    .line 239
    .line 240
    iget-object v8, v2, Lb1;->e:Lw3;

    .line 241
    .line 242
    invoke-direct {v7, v8}, La1;-><init>(Lw3;)V

    .line 243
    .line 244
    .line 245
    if-eqz v6, :cond_9

    .line 246
    .line 247
    iget-object v6, v2, Lb1;->f:Lf6;

    .line 248
    .line 249
    invoke-virtual {v6}, Lf6;->c()Lh6;

    .line 250
    .line 251
    .line 252
    move-result-object v6
    :try_end_a
    .catchall {:try_start_a .. :try_end_a} :catchall_6

    .line 253
    :try_start_b
    invoke-static {v6}, Lm2;->i(Lh6;)V
    :try_end_b
    .catchall {:try_start_b .. :try_end_b} :catchall_3

    .line 254
    .line 255
    .line 256
    :try_start_c
    invoke-virtual {v6, v5}, Lh6;->e(Z)V

    .line 257
    .line 258
    .line 259
    iget-object v5, v2, Lb1;->b:Lb4;

    .line 260
    .line 261
    invoke-virtual {v5}, Lb4;->a()V

    .line 262
    .line 263
    .line 264
    invoke-virtual {v7}, La1;->b()V

    .line 265
    .line 266
    .line 267
    goto :goto_3

    .line 268
    :catchall_3
    move-exception v0

    .line 269
    invoke-virtual {v6, v4}, Lh6;->e(Z)V

    .line 270
    .line 271
    .line 272
    throw v0

    .line 273
    :cond_9
    :goto_3
    invoke-virtual {v7}, La1;->a()V

    .line 274
    .line 275
    .line 276
    :cond_a
    iget-object v5, v2, Lb1;->q:Lx0;

    .line 277
    .line 278
    invoke-virtual {v5}, Lx0;->h()V
    :try_end_c
    .catchall {:try_start_c .. :try_end_c} :catchall_6

    .line 279
    .line 280
    .line 281
    :cond_b
    monitor-exit v1

    .line 282
    iget-object v1, v2, Lb1;->a:Ls5;

    .line 283
    .line 284
    iget-object v5, v1, Ls5;->b:Ljava/lang/Object;

    .line 285
    .line 286
    monitor-enter v5

    .line 287
    :try_start_d
    iget-object v6, v1, Ls5;->c:Ljava/util/ArrayList;

    .line 288
    .line 289
    invoke-virtual {v6, v2}, Ljava/util/ArrayList;->remove(Ljava/lang/Object;)Z

    .line 290
    .line 291
    .line 292
    iput-object v3, v1, Ls5;->d:Ljava/util/List;

    .line 293
    .line 294
    iget-object v6, v1, Ls5;->e:Lz3;

    .line 295
    .line 296
    iget v7, v6, Lz3;->b:I

    .line 297
    .line 298
    if-lez v7, :cond_d

    .line 299
    .line 300
    iget-object v8, v6, Lz3;->a:[Ljava/lang/Object;

    .line 301
    .line 302
    :cond_c
    aget-object v9, v8, v4

    .line 303
    .line 304
    invoke-virtual {v2, v9}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 305
    .line 306
    .line 307
    move-result v9

    .line 308
    if-nez v9, :cond_e

    .line 309
    .line 310
    add-int/lit8 v4, v4, 0x1

    .line 311
    .line 312
    if-lt v4, v7, :cond_c

    .line 313
    .line 314
    :cond_d
    const/4 v4, -0x1

    .line 315
    :cond_e
    if-ltz v4, :cond_f

    .line 316
    .line 317
    invoke-virtual {v6, v4}, Lz3;->c(I)V

    .line 318
    .line 319
    .line 320
    :cond_f
    iget-object v1, v1, Ls5;->f:Ljava/util/ArrayList;

    .line 321
    .line 322
    invoke-virtual {v1, v2}, Ljava/util/ArrayList;->remove(Ljava/lang/Object;)Z
    :try_end_d
    .catchall {:try_start_d .. :try_end_d} :catchall_5

    .line 323
    .line 324
    .line 325
    monitor-exit v5

    .line 326
    iget-object v1, v0, Ls5;->b:Ljava/lang/Object;

    .line 327
    .line 328
    monitor-enter v1

    .line 329
    :try_start_e
    iget-object v2, v0, Ls5;->l:Lv6;

    .line 330
    .line 331
    invoke-virtual {v2}, Lv6;->a()Ljava/lang/Object;

    .line 332
    .line 333
    .line 334
    move-result-object v2

    .line 335
    check-cast v2, Lq5;

    .line 336
    .line 337
    sget-object v4, Lq5;->e:Lq5;

    .line 338
    .line 339
    invoke-virtual {v2, v4}, Ljava/lang/Enum;->compareTo(Ljava/lang/Enum;)I

    .line 340
    .line 341
    .line 342
    move-result v2

    .line 343
    if-ltz v2, :cond_10

    .line 344
    .line 345
    iget-object v2, v0, Ls5;->l:Lv6;

    .line 346
    .line 347
    sget-object v4, Lq5;->b:Lq5;

    .line 348
    .line 349
    invoke-virtual {v2, v4}, Lv6;->b(Ljava/lang/Object;)V
    :try_end_e
    .catchall {:try_start_e .. :try_end_e} :catchall_4

    .line 350
    .line 351
    .line 352
    :cond_10
    monitor-exit v1

    .line 353
    iget-object v0, v0, Ls5;->m:Lt2;

    .line 354
    .line 355
    new-instance v1, Ls2;

    .line 356
    .line 357
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 358
    .line 359
    .line 360
    const-string v2, "Job was cancelled"

    .line 361
    .line 362
    invoke-direct {v1, v2, v3, v0}, Ls2;-><init>(Ljava/lang/String;Ljava/lang/Throwable;Lr2;)V

    .line 363
    .line 364
    .line 365
    invoke-virtual {v0, v1}, Ly2;->i(Ljava/lang/Object;)Z

    .line 366
    .line 367
    .line 368
    sget-object v0, Ld6;->a:Ljava/util/ArrayList;

    .line 369
    .line 370
    invoke-static {v0}, Ls;->f(Ljava/lang/Iterable;)Ljava/util/List;

    .line 371
    .line 372
    .line 373
    move-result-object v0

    .line 374
    return-object v0

    .line 375
    :catchall_4
    move-exception v0

    .line 376
    monitor-exit v1

    .line 377
    throw v0

    .line 378
    :catchall_5
    move-exception v0

    .line 379
    monitor-exit v5

    .line 380
    throw v0

    .line 381
    :cond_11
    :try_start_f
    const-string v0, "Composition is disposed while composing. If dispose is triggered by a call in @Composable function, consider wrapping it with SideEffect block."

    .line 382
    .line 383
    invoke-static {v0}, Lf;->p(Ljava/lang/String;)V

    .line 384
    .line 385
    .line 386
    throw v3
    :try_end_f
    .catchall {:try_start_f .. :try_end_f} :catchall_6

    .line 387
    :catchall_6
    move-exception v0

    .line 388
    monitor-exit v1

    .line 389
    throw v0

    .line 390
    :cond_12
    const-string v0, "The composition is disposed"

    .line 391
    .line 392
    invoke-static {v0}, Lf;->p(Ljava/lang/String;)V

    .line 393
    .line 394
    .line 395
    throw v3
.end method
