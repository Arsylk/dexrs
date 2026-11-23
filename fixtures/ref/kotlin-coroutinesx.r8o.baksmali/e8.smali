.class public final Le8;
.super Ljava/lang/Object;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Li4;
.implements Lj4;


# static fields
.field public static final synthetic f:J


# instance fields
.field private volatile synthetic _state$volatile:Ljava/lang/Object;

.field public b:[Lf8;

.field public c:I

.field public d:I

.field public e:I


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 1
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 2
    .line 3
    const-class v1, Le8;

    .line 4
    .line 5
    const-string v2, "_state$volatile"

    .line 6
    .line 7
    invoke-virtual {v1, v2}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;

    .line 8
    .line 9
    .line 10
    move-result-object v1

    .line 11
    invoke-virtual {v0, v1}, Lsun/misc/Unsafe;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    .line 12
    .line 13
    .line 14
    move-result-wide v0

    .line 15
    sput-wide v0, Le8;->f:J

    .line 16
    .line 17
    return-void
.end method

.method public constructor <init>(Ljava/lang/Object;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Le8;->_state$volatile:Ljava/lang/Object;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;
    .registers 3

    .line 1
    invoke-virtual {p0, p1}, Le8;->d(Ljava/lang/Object;)V

    .line 2
    .line 3
    .line 4
    sget-object p0, Lc9;->a:Lc9;

    .line 5
    .line 6
    return-object p0
.end method

.method public final b(Lj4;Lg1;)Ljava/lang/Object;
    .registers 20

    .line 1
    move-object/from16 v1, p0

    .line 2
    .line 3
    move-object/from16 v0, p2

    .line 4
    .line 5
    instance-of v2, v0, Ld8;

    .line 6
    .line 7
    if-eqz v2, :cond_0

    .line 8
    .line 9
    move-object v2, v0

    .line 10
    check-cast v2, Ld8;

    .line 11
    .line 12
    iget v3, v2, Ld8;->l:I

    .line 13
    .line 14
    const/high16 v4, -0x80000000

    .line 15
    .line 16
    and-int v5, v3, v4

    .line 17
    .line 18
    if-eqz v5, :cond_0

    .line 19
    .line 20
    sub-int/2addr v3, v4

    .line 21
    iput v3, v2, Ld8;->l:I

    .line 22
    .line 23
    goto :goto_0

    .line 24
    :cond_0
    new-instance v2, Ld8;

    .line 25
    .line 26
    invoke-direct {v2, v1, v0}, Ld8;-><init>(Le8;Lg1;)V

    .line 27
    .line 28
    .line 29
    :goto_0
    iget-object v0, v2, Ld8;->j:Ljava/lang/Object;

    .line 30
    .line 31
    sget-object v3, Lx1;->b:Lx1;

    .line 32
    .line 33
    iget v4, v2, Ld8;->l:I

    .line 34
    .line 35
    const/4 v5, 0x3

    .line 36
    const/4 v6, 0x0

    .line 37
    const/4 v7, 0x0

    .line 38
    const/4 v8, 0x2

    .line 39
    const/4 v9, 0x1

    .line 40
    if-eqz v4, :cond_4

    .line 41
    .line 42
    if-eq v4, v9, :cond_3

    .line 43
    .line 44
    if-eq v4, v8, :cond_2

    .line 45
    .line 46
    if-ne v4, v5, :cond_1

    .line 47
    .line 48
    iget-object v1, v2, Ld8;->i:Ljava/lang/Object;

    .line 49
    .line 50
    iget-object v4, v2, Ld8;->h:Lc6;

    .line 51
    .line 52
    iget-object v10, v2, Ld8;->g:Lf8;

    .line 53
    .line 54
    iget-object v11, v2, Ld8;->f:Lj4;

    .line 55
    .line 56
    iget-object v12, v2, Ld8;->e:Le8;

    .line 57
    .line 58
    :try_start_0
    invoke-static {v0}, Lw5;->o(Ljava/lang/Object;)V
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 59
    .line 60
    .line 61
    move-object v0, v1

    .line 62
    goto/16 :goto_6

    .line 63
    .line 64
    :cond_1
    const-string v0, "call to \'resume\' before \'invoke\' with coroutine"

    .line 65
    .line 66
    invoke-static {v0}, Lq;->a(Ljava/lang/String;)V

    .line 67
    .line 68
    .line 69
    return-object v6

    .line 70
    :cond_2
    iget-object v1, v2, Ld8;->i:Ljava/lang/Object;

    .line 71
    .line 72
    iget-object v4, v2, Ld8;->h:Lc6;

    .line 73
    .line 74
    iget-object v10, v2, Ld8;->g:Lf8;

    .line 75
    .line 76
    iget-object v11, v2, Ld8;->f:Lj4;

    .line 77
    .line 78
    iget-object v12, v2, Ld8;->e:Le8;

    .line 79
    .line 80
    :try_start_1
    invoke-static {v0}, Lw5;->o(Ljava/lang/Object;)V
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 81
    .line 82
    .line 83
    goto/16 :goto_5

    .line 84
    .line 85
    :cond_3
    iget-object v10, v2, Ld8;->g:Lf8;

    .line 86
    .line 87
    iget-object v1, v2, Ld8;->f:Lj4;

    .line 88
    .line 89
    iget-object v4, v2, Ld8;->e:Le8;

    .line 90
    .line 91
    :try_start_2
    invoke-static {v0}, Lw5;->o(Ljava/lang/Object;)V
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    .line 92
    .line 93
    .line 94
    move-object v0, v1

    .line 95
    move-object v1, v4

    .line 96
    goto :goto_2

    .line 97
    :catchall_0
    move-exception v0

    .line 98
    move-object v12, v4

    .line 99
    goto/16 :goto_7

    .line 100
    .line 101
    :cond_4
    invoke-static {v0}, Lw5;->o(Ljava/lang/Object;)V

    .line 102
    .line 103
    .line 104
    monitor-enter p0

    .line 105
    :try_start_3
    iget-object v0, v1, Le8;->b:[Lf8;

    .line 106
    .line 107
    if-nez v0, :cond_5

    .line 108
    .line 109
    new-array v0, v8, [Lf8;

    .line 110
    .line 111
    iput-object v0, v1, Le8;->b:[Lf8;

    .line 112
    .line 113
    goto :goto_1

    .line 114
    :cond_5
    iget v4, v1, Le8;->c:I

    .line 115
    .line 116
    array-length v10, v0

    .line 117
    if-lt v4, v10, :cond_6

    .line 118
    .line 119
    array-length v4, v0

    .line 120
    shl-int/2addr v4, v9

    .line 121
    invoke-static {v0, v4}, Ljava/util/Arrays;->copyOf([Ljava/lang/Object;I)[Ljava/lang/Object;

    .line 122
    .line 123
    .line 124
    move-result-object v0

    .line 125
    move-object v4, v0

    .line 126
    check-cast v4, [Lf8;

    .line 127
    .line 128
    iput-object v4, v1, Le8;->b:[Lf8;

    .line 129
    .line 130
    check-cast v0, [Lf8;

    .line 131
    .line 132
    :cond_6
    :goto_1
    iget v4, v1, Le8;->d:I

    .line 133
    .line 134
    :cond_7
    aget-object v10, v0, v4

    .line 135
    .line 136
    if-nez v10, :cond_8

    .line 137
    .line 138
    new-instance v10, Lf8;

    .line 139
    .line 140
    invoke-direct {v10}, Lf8;-><init>()V

    .line 141
    .line 142
    .line 143
    aput-object v10, v0, v4

    .line 144
    .line 145
    :cond_8
    add-int/lit8 v4, v4, 0x1

    .line 146
    .line 147
    array-length v11, v0

    .line 148
    if-lt v4, v11, :cond_9

    .line 149
    .line 150
    move v4, v7

    .line 151
    :cond_9
    iget-object v11, v10, Lf8;->a:Ljava/util/concurrent/atomic/AtomicReference;

    .line 152
    .line 153
    invoke-virtual {v11}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 154
    .line 155
    .line 156
    move-result-object v12

    .line 157
    if-nez v12, :cond_7

    .line 158
    .line 159
    sget-object v0, Lw5;->d:Lp2;

    .line 160
    .line 161
    invoke-virtual {v11, v0}, Ljava/util/concurrent/atomic/AtomicReference;->set(Ljava/lang/Object;)V

    .line 162
    .line 163
    .line 164
    iput v4, v1, Le8;->d:I

    .line 165
    .line 166
    iget v0, v1, Le8;->c:I

    .line 167
    .line 168
    add-int/2addr v0, v9

    .line 169
    iput v0, v1, Le8;->c:I
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_4

    .line 170
    .line 171
    monitor-exit p0

    .line 172
    move-object/from16 v0, p1

    .line 173
    .line 174
    :goto_2
    :try_start_4
    iget-object v4, v2, Lg1;->c:Ll1;

    .line 175
    .line 176
    invoke-virtual {v4}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 177
    .line 178
    .line 179
    sget-object v11, Lh1;->d:Lh1;

    .line 180
    .line 181
    invoke-interface {v4, v11}, Ll1;->b(Lk1;)Lj1;

    .line 182
    .line 183
    .line 184
    move-result-object v4

    .line 185
    check-cast v4, Lc6;
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_2

    .line 186
    .line 187
    move-object v11, v0

    .line 188
    move-object v12, v1

    .line 189
    move-object v0, v6

    .line 190
    :cond_a
    :goto_3
    if-eqz v12, :cond_14

    .line 191
    .line 192
    :try_start_5
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 193
    .line 194
    sget-wide v13, Le8;->f:J

    .line 195
    .line 196
    invoke-virtual {v1, v12, v13, v14}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 197
    .line 198
    .line 199
    move-result-object v1

    .line 200
    if-eqz v4, :cond_b

    .line 201
    .line 202
    invoke-interface {v4}, Lc6;->a()Z

    .line 203
    .line 204
    .line 205
    move-result v13

    .line 206
    if-nez v13, :cond_b

    .line 207
    .line 208
    invoke-interface {v4}, Lc6;->d()Ljava/util/concurrent/CancellationException;

    .line 209
    .line 210
    .line 211
    move-result-object v0

    .line 212
    throw v0

    .line 213
    :cond_b
    if-eqz v0, :cond_c

    .line 214
    .line 215
    invoke-virtual {v0, v1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 216
    .line 217
    .line 218
    move-result v13

    .line 219
    if-nez v13, :cond_e

    .line 220
    .line 221
    :cond_c
    sget-object v0, Lc3;->d:Lp2;

    .line 222
    .line 223
    if-ne v1, v0, :cond_d

    .line 224
    .line 225
    move-object v0, v6

    .line 226
    goto :goto_4

    .line 227
    :cond_d
    move-object v0, v1

    .line 228
    :goto_4
    iput-object v12, v2, Ld8;->e:Le8;

    .line 229
    .line 230
    iput-object v11, v2, Ld8;->f:Lj4;

    .line 231
    .line 232
    iput-object v10, v2, Ld8;->g:Lf8;

    .line 233
    .line 234
    iput-object v4, v2, Ld8;->h:Lc6;

    .line 235
    .line 236
    iput-object v1, v2, Ld8;->i:Ljava/lang/Object;

    .line 237
    .line 238
    iput v8, v2, Ld8;->l:I

    .line 239
    .line 240
    invoke-interface {v11, v0, v2}, Lj4;->a(Ljava/lang/Object;Lf1;)Ljava/lang/Object;

    .line 241
    .line 242
    .line 243
    move-result-object v0

    .line 244
    if-eq v0, v3, :cond_12

    .line 245
    .line 246
    :goto_5
    move-object v0, v1

    .line 247
    :cond_e
    iget-object v1, v10, Lf8;->a:Ljava/util/concurrent/atomic/AtomicReference;

    .line 248
    .line 249
    sget-object v13, Lw5;->d:Lp2;

    .line 250
    .line 251
    invoke-virtual {v1, v13}, Ljava/util/concurrent/atomic/AtomicReference;->getAndSet(Ljava/lang/Object;)Ljava/lang/Object;

    .line 252
    .line 253
    .line 254
    move-result-object v1

    .line 255
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 256
    .line 257
    .line 258
    sget-boolean v14, La3;->a:Z

    .line 259
    .line 260
    sget-object v14, Lw5;->e:Lp2;

    .line 261
    .line 262
    if-eq v1, v14, :cond_a

    .line 263
    .line 264
    iput-object v12, v2, Ld8;->e:Le8;

    .line 265
    .line 266
    iput-object v11, v2, Ld8;->f:Lj4;

    .line 267
    .line 268
    iput-object v10, v2, Ld8;->g:Lf8;

    .line 269
    .line 270
    iput-object v4, v2, Ld8;->h:Lc6;

    .line 271
    .line 272
    iput-object v0, v2, Ld8;->i:Ljava/lang/Object;

    .line 273
    .line 274
    iput v5, v2, Ld8;->l:I

    .line 275
    .line 276
    sget-object v1, Lc9;->a:Lc9;

    .line 277
    .line 278
    new-instance v14, Lz;

    .line 279
    .line 280
    invoke-static {v2}, Ly8;->g(Lf1;)Lf1;

    .line 281
    .line 282
    .line 283
    move-result-object v15

    .line 284
    invoke-direct {v14, v9, v15}, Lz;-><init>(ILf1;)V

    .line 285
    .line 286
    .line 287
    invoke-virtual {v14}, Lz;->t()V

    .line 288
    .line 289
    .line 290
    iget-object v15, v10, Lf8;->a:Ljava/util/concurrent/atomic/AtomicReference;

    .line 291
    .line 292
    :cond_f
    invoke-virtual {v15, v13, v14}, Ljava/util/concurrent/atomic/AtomicReference;->compareAndSet(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 293
    .line 294
    .line 295
    move-result v16

    .line 296
    if-nez v16, :cond_10

    .line 297
    .line 298
    invoke-virtual {v15}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 299
    .line 300
    .line 301
    move-result-object v5

    .line 302
    if-eq v5, v13, :cond_f

    .line 303
    .line 304
    sget-boolean v5, La3;->a:Z

    .line 305
    .line 306
    invoke-virtual {v14, v1}, Lz;->j(Ljava/lang/Object;)V

    .line 307
    .line 308
    .line 309
    :cond_10
    invoke-virtual {v14}, Lz;->s()Ljava/lang/Object;

    .line 310
    .line 311
    .line 312
    move-result-object v5

    .line 313
    sget-object v13, Lx1;->b:Lx1;

    .line 314
    .line 315
    if-ne v5, v13, :cond_11

    .line 316
    .line 317
    move-object v1, v5

    .line 318
    :cond_11
    if-ne v1, v3, :cond_13

    .line 319
    .line 320
    :cond_12
    return-object v3

    .line 321
    :cond_13
    :goto_6
    const/4 v5, 0x3

    .line 322
    goto/16 :goto_3

    .line 323
    .line 324
    :cond_14
    new-instance v0, Ljava/lang/ClassCastException;

    .line 325
    .line 326
    invoke-direct {v0}, Ljava/lang/ClassCastException;-><init>()V

    .line 327
    .line 328
    .line 329
    throw v0
    :try_end_5
    .catchall {:try_start_5 .. :try_end_5} :catchall_1

    .line 330
    :catchall_1
    move-exception v0

    .line 331
    goto :goto_7

    .line 332
    :catchall_2
    move-exception v0

    .line 333
    move-object v12, v1

    .line 334
    :goto_7
    monitor-enter v12

    .line 335
    :try_start_6
    iget v1, v12, Le8;->c:I

    .line 336
    .line 337
    add-int/lit8 v1, v1, -0x1

    .line 338
    .line 339
    iput v1, v12, Le8;->c:I

    .line 340
    .line 341
    if-nez v1, :cond_15

    .line 342
    .line 343
    iput v7, v12, Le8;->d:I

    .line 344
    .line 345
    :cond_15
    invoke-virtual {v10}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 346
    .line 347
    .line 348
    iget-object v1, v10, Lf8;->a:Ljava/util/concurrent/atomic/AtomicReference;

    .line 349
    .line 350
    invoke-virtual {v1, v6}, Ljava/util/concurrent/atomic/AtomicReference;->set(Ljava/lang/Object;)V
    :try_end_6
    .catchall {:try_start_6 .. :try_end_6} :catchall_3

    .line 351
    .line 352
    .line 353
    monitor-exit v12

    .line 354
    throw v0

    .line 355
    :catchall_3
    move-exception v0

    .line 356
    monitor-exit v12

    .line 357
    throw v0

    .line 358
    :catchall_4
    move-exception v0

    .line 359
    monitor-exit p0

    .line 360
    throw v0
.end method

.method public final c()Ljava/lang/Object;
    .registers 5

    .line 1
    sget-object v0, Lc3;->d:Lp2;

    .line 2
    .line 3
    sget-object v1, Li;->a:Lsun/misc/Unsafe;

    .line 4
    .line 5
    sget-wide v2, Le8;->f:J

    .line 6
    .line 7
    invoke-virtual {v1, p0, v2, v3}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    if-ne p0, v0, :cond_0

    .line 12
    .line 13
    const/4 p0, 0x0

    .line 14
    :cond_0
    return-object p0
.end method

.method public final d(Ljava/lang/Object;)V
    .registers 10

    .line 1
    if-nez p1, :cond_0

    .line 2
    .line 3
    sget-object p1, Lc3;->d:Lp2;

    .line 4
    .line 5
    :cond_0
    monitor-enter p0

    .line 6
    :try_start_0
    sget-object v0, Li;->a:Lsun/misc/Unsafe;

    .line 7
    .line 8
    sget-wide v1, Le8;->f:J

    .line 9
    .line 10
    invoke-virtual {v0, p0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 11
    .line 12
    .line 13
    move-result-object v3

    .line 14
    invoke-static {v3, p1}, Lw5;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 15
    .line 16
    .line 17
    move-result v3
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 18
    if-eqz v3, :cond_1

    .line 19
    .line 20
    monitor-exit p0

    .line 21
    return-void

    .line 22
    :cond_1
    :try_start_1
    invoke-virtual {v0, p0, v1, v2, p1}, Lsun/misc/Unsafe;->putObjectVolatile(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 23
    .line 24
    .line 25
    iget p1, p0, Le8;->e:I

    .line 26
    .line 27
    and-int/lit8 v0, p1, 0x1

    .line 28
    .line 29
    if-nez v0, :cond_8

    .line 30
    .line 31
    add-int/lit8 p1, p1, 0x1

    .line 32
    .line 33
    iput p1, p0, Le8;->e:I

    .line 34
    .line 35
    iget-object v0, p0, Le8;->b:[Lf8;
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_1

    .line 36
    .line 37
    monitor-exit p0

    .line 38
    :goto_0
    if-eqz v0, :cond_6

    .line 39
    .line 40
    array-length v1, v0

    .line 41
    const/4 v2, 0x0

    .line 42
    :goto_1
    if-ge v2, v1, :cond_6

    .line 43
    .line 44
    aget-object v3, v0, v2

    .line 45
    .line 46
    if-eqz v3, :cond_5

    .line 47
    .line 48
    iget-object v3, v3, Lf8;->a:Ljava/util/concurrent/atomic/AtomicReference;

    .line 49
    .line 50
    :goto_2
    invoke-virtual {v3}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 51
    .line 52
    .line 53
    move-result-object v4

    .line 54
    if-eqz v4, :cond_5

    .line 55
    .line 56
    sget-object v5, Lw5;->e:Lp2;

    .line 57
    .line 58
    if-eq v4, v5, :cond_5

    .line 59
    .line 60
    sget-object v6, Lw5;->d:Lp2;

    .line 61
    .line 62
    if-ne v4, v6, :cond_3

    .line 63
    .line 64
    :cond_2
    invoke-virtual {v3, v4, v5}, Ljava/util/concurrent/atomic/AtomicReference;->compareAndSet(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 65
    .line 66
    .line 67
    move-result v6

    .line 68
    if-nez v6, :cond_5

    .line 69
    .line 70
    invoke-virtual {v3}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 71
    .line 72
    .line 73
    move-result-object v6

    .line 74
    if-eq v6, v4, :cond_2

    .line 75
    .line 76
    goto :goto_2

    .line 77
    :cond_3
    invoke-virtual {v3, v4, v6}, Ljava/util/concurrent/atomic/AtomicReference;->compareAndSet(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 78
    .line 79
    .line 80
    move-result v5

    .line 81
    if-eqz v5, :cond_4

    .line 82
    .line 83
    check-cast v4, Lz;

    .line 84
    .line 85
    sget-object v3, Lc9;->a:Lc9;

    .line 86
    .line 87
    invoke-virtual {v4, v3}, Lz;->j(Ljava/lang/Object;)V

    .line 88
    .line 89
    .line 90
    goto :goto_3

    .line 91
    :cond_4
    invoke-virtual {v3}, Ljava/util/concurrent/atomic/AtomicReference;->get()Ljava/lang/Object;

    .line 92
    .line 93
    .line 94
    move-result-object v5

    .line 95
    if-eq v5, v4, :cond_3

    .line 96
    .line 97
    goto :goto_2

    .line 98
    :cond_5
    :goto_3
    add-int/lit8 v2, v2, 0x1

    .line 99
    .line 100
    goto :goto_1

    .line 101
    :cond_6
    monitor-enter p0

    .line 102
    :try_start_2
    iget v0, p0, Le8;->e:I

    .line 103
    .line 104
    if-ne v0, p1, :cond_7

    .line 105
    .line 106
    add-int/lit8 p1, p1, 0x1

    .line 107
    .line 108
    iput p1, p0, Le8;->e:I
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    .line 109
    .line 110
    monitor-exit p0

    .line 111
    return-void

    .line 112
    :cond_7
    :try_start_3
    iget-object p1, p0, Le8;->b:[Lf8;
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_0

    .line 113
    .line 114
    monitor-exit p0

    .line 115
    move v7, v0

    .line 116
    move-object v0, p1

    .line 117
    move p1, v7

    .line 118
    goto :goto_0

    .line 119
    :catchall_0
    move-exception p1

    .line 120
    monitor-exit p0

    .line 121
    throw p1

    .line 122
    :cond_8
    add-int/lit8 p1, p1, 0x2

    .line 123
    .line 124
    :try_start_4
    iput p1, p0, Le8;->e:I
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_1

    .line 125
    .line 126
    monitor-exit p0

    .line 127
    return-void

    .line 128
    :catchall_1
    move-exception p1

    .line 129
    monitor-exit p0

    .line 130
    throw p1
.end method
