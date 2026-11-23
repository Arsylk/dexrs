.class public final Ld1;
.super Ls;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"


# instance fields
.field public final q:Lp;


# direct methods
.method public constructor <init>(ILp;)V
    .registers 6

    .line 1
    invoke-direct {p0, p1}, Ls;-><init>(I)V

    .line 2
    .line 3
    .line 4
    iput-object p2, p0, Ld1;->q:Lp;

    .line 5
    .line 6
    sget-object p0, Lp;->b:Lp;

    .line 7
    .line 8
    const/4 v0, 0x0

    .line 9
    const/4 v1, 0x1

    .line 10
    if-eq p2, p0, :cond_1

    .line 11
    .line 12
    if-lt p1, v1, :cond_0

    .line 13
    .line 14
    return-void

    .line 15
    :cond_0
    const-string p0, "Buffered channel capacity must be at least 1, but "

    .line 16
    .line 17
    const-string p2, " was specified"

    .line 18
    .line 19
    invoke-static {p0, p1, p2}, Lq;->b(Ljava/lang/String;ILjava/lang/Object;)V

    .line 20
    .line 21
    .line 22
    throw v0

    .line 23
    :cond_1
    new-instance p0, Ljava/lang/StringBuilder;

    .line 24
    .line 25
    const-string p1, "This implementation does not support suspension for senders, use "

    .line 26
    .line 27
    invoke-direct {p0, p1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 28
    .line 29
    .line 30
    sget-object p1, Lh7;->a:Li7;

    .line 31
    .line 32
    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 33
    .line 34
    .line 35
    new-instance p1, Lk0;

    .line 36
    .line 37
    const-class p1, Ls;

    .line 38
    .line 39
    invoke-virtual {p1}, Ljava/lang/Class;->isAnonymousClass()Z

    .line 40
    .line 41
    .line 42
    move-result p2

    .line 43
    if-nez p2, :cond_7

    .line 44
    .line 45
    invoke-virtual {p1}, Ljava/lang/Class;->isLocalClass()Z

    .line 46
    .line 47
    .line 48
    move-result p2

    .line 49
    if-eqz p2, :cond_4

    .line 50
    .line 51
    invoke-virtual {p1}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    .line 52
    .line 53
    .line 54
    move-result-object v0

    .line 55
    invoke-virtual {p1}, Ljava/lang/Class;->getEnclosingMethod()Ljava/lang/reflect/Method;

    .line 56
    .line 57
    .line 58
    move-result-object p2

    .line 59
    const/16 v2, 0x24

    .line 60
    .line 61
    if-nez p2, :cond_3

    .line 62
    .line 63
    invoke-virtual {p1}, Ljava/lang/Class;->getEnclosingConstructor()Ljava/lang/reflect/Constructor;

    .line 64
    .line 65
    .line 66
    move-result-object p1

    .line 67
    if-nez p1, :cond_2

    .line 68
    .line 69
    const/4 p1, 0x0

    .line 70
    invoke-virtual {v0, v2, p1}, Ljava/lang/String;->indexOf(II)I

    .line 71
    .line 72
    .line 73
    move-result p1

    .line 74
    const/4 p2, -0x1

    .line 75
    if-eq p1, p2, :cond_7

    .line 76
    .line 77
    add-int/2addr p1, v1

    .line 78
    invoke-virtual {v0}, Ljava/lang/String;->length()I

    .line 79
    .line 80
    .line 81
    move-result p2

    .line 82
    invoke-virtual {v0, p1, p2}, Ljava/lang/String;->substring(II)Ljava/lang/String;

    .line 83
    .line 84
    .line 85
    move-result-object v0

    .line 86
    goto :goto_0

    .line 87
    :cond_2
    new-instance p2, Ljava/lang/StringBuilder;

    .line 88
    .line 89
    invoke-direct {p2}, Ljava/lang/StringBuilder;-><init>()V

    .line 90
    .line 91
    .line 92
    invoke-virtual {p1}, Ljava/lang/reflect/Constructor;->getName()Ljava/lang/String;

    .line 93
    .line 94
    .line 95
    move-result-object p1

    .line 96
    invoke-virtual {p2, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 97
    .line 98
    .line 99
    invoke-virtual {p2, v2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 100
    .line 101
    .line 102
    invoke-virtual {p2}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 103
    .line 104
    .line 105
    move-result-object p1

    .line 106
    invoke-static {v0, p1}, Lm8;->m(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    .line 107
    .line 108
    .line 109
    move-result-object v0

    .line 110
    goto :goto_0

    .line 111
    :cond_3
    new-instance p1, Ljava/lang/StringBuilder;

    .line 112
    .line 113
    invoke-direct {p1}, Ljava/lang/StringBuilder;-><init>()V

    .line 114
    .line 115
    .line 116
    invoke-virtual {p2}, Ljava/lang/reflect/Method;->getName()Ljava/lang/String;

    .line 117
    .line 118
    .line 119
    move-result-object p2

    .line 120
    invoke-virtual {p1, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 121
    .line 122
    .line 123
    invoke-virtual {p1, v2}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 124
    .line 125
    .line 126
    invoke-virtual {p1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 127
    .line 128
    .line 129
    move-result-object p1

    .line 130
    invoke-static {v0, p1}, Lm8;->m(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    .line 131
    .line 132
    .line 133
    move-result-object v0

    .line 134
    goto :goto_0

    .line 135
    :cond_4
    invoke-virtual {p1}, Ljava/lang/Class;->isArray()Z

    .line 136
    .line 137
    .line 138
    move-result p2

    .line 139
    if-eqz p2, :cond_6

    .line 140
    .line 141
    invoke-virtual {p1}, Ljava/lang/Class;->getComponentType()Ljava/lang/Class;

    .line 142
    .line 143
    .line 144
    move-result-object p1

    .line 145
    invoke-virtual {p1}, Ljava/lang/Class;->isPrimitive()Z

    .line 146
    .line 147
    .line 148
    move-result p2

    .line 149
    const-string v1, "Array"

    .line 150
    .line 151
    if-eqz p2, :cond_5

    .line 152
    .line 153
    invoke-virtual {p1}, Ljava/lang/Class;->getName()Ljava/lang/String;

    .line 154
    .line 155
    .line 156
    move-result-object p1

    .line 157
    invoke-static {p1}, Lc3;->h(Ljava/lang/String;)Ljava/lang/String;

    .line 158
    .line 159
    .line 160
    move-result-object p1

    .line 161
    if-eqz p1, :cond_5

    .line 162
    .line 163
    invoke-virtual {p1, v1}, Ljava/lang/String;->concat(Ljava/lang/String;)Ljava/lang/String;

    .line 164
    .line 165
    .line 166
    move-result-object v0

    .line 167
    :cond_5
    if-nez v0, :cond_7

    .line 168
    .line 169
    move-object v0, v1

    .line 170
    goto :goto_0

    .line 171
    :cond_6
    invoke-virtual {p1}, Ljava/lang/Class;->getName()Ljava/lang/String;

    .line 172
    .line 173
    .line 174
    move-result-object p2

    .line 175
    invoke-static {p2}, Lc3;->h(Ljava/lang/String;)Ljava/lang/String;

    .line 176
    .line 177
    .line 178
    move-result-object v0

    .line 179
    if-nez v0, :cond_7

    .line 180
    .line 181
    invoke-virtual {p1}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    .line 182
    .line 183
    .line 184
    move-result-object v0

    .line 185
    :cond_7
    :goto_0
    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 186
    .line 187
    .line 188
    const-string p1, " instead"

    .line 189
    .line 190
    invoke-virtual {p0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 191
    .line 192
    .line 193
    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 194
    .line 195
    .line 196
    move-result-object p0

    .line 197
    new-instance p1, Ljava/lang/IllegalArgumentException;

    .line 198
    .line 199
    invoke-virtual {p0}, Ljava/lang/Object;->toString()Ljava/lang/String;

    .line 200
    .line 201
    .line 202
    move-result-object p0

    .line 203
    invoke-direct {p1, p0}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    .line 204
    .line 205
    .line 206
    throw p1
.end method


# virtual methods
.method public final q(Ljava/lang/Object;Ln8;)Ljava/lang/Object;
    .registers 27

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    const-string v8, "unexpected"

    .line 4
    .line 5
    const/4 v10, 0x4

    .line 6
    const/4 v11, 0x3

    .line 7
    sget-object v12, Ls;->c:Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;

    .line 8
    .line 9
    sget-wide v1, Ls;->o:J

    .line 10
    .line 11
    const/4 v13, 0x0

    .line 12
    const-wide v14, 0xfffffffffffffffL

    .line 13
    .line 14
    .line 15
    .line 16
    .line 17
    const/4 v3, 0x1

    .line 18
    const/16 v16, 0x0

    .line 19
    .line 20
    iget-object v5, v0, Ld1;->q:Lp;

    .line 21
    .line 22
    sget-object v6, Lp;->d:Lp;

    .line 23
    .line 24
    sget-object v17, Lc9;->a:Lc9;

    .line 25
    .line 26
    if-ne v5, v6, :cond_f

    .line 27
    .line 28
    sget-object v18, Lw5;->a:Le0;

    .line 29
    .line 30
    sget-object v5, Li;->a:Lsun/misc/Unsafe;

    .line 31
    .line 32
    sget-wide v6, Ls;->p:J

    .line 33
    .line 34
    invoke-virtual {v5, v0, v6, v7}, Lsun/misc/Unsafe;->getLongVolatile(Ljava/lang/Object;J)J

    .line 35
    .line 36
    .line 37
    move-result-wide v6

    .line 38
    invoke-virtual {v0, v6, v7, v13}, Ls;->r(JZ)Z

    .line 39
    .line 40
    .line 41
    move-result v19

    .line 42
    if-eqz v19, :cond_0

    .line 43
    .line 44
    move v6, v13

    .line 45
    goto :goto_0

    .line 46
    :cond_0
    and-long/2addr v6, v14

    .line 47
    invoke-virtual {v0, v6, v7}, Ls;->a(J)Z

    .line 48
    .line 49
    .line 50
    move-result v6

    .line 51
    xor-int/2addr v6, v3

    .line 52
    :goto_0
    if-eqz v6, :cond_1

    .line 53
    .line 54
    :goto_1
    move-object/from16 v2, v18

    .line 55
    .line 56
    goto/16 :goto_4

    .line 57
    .line 58
    :cond_1
    sget-object v6, Lu;->j:Lp2;

    .line 59
    .line 60
    invoke-virtual {v5, v0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 61
    .line 62
    .line 63
    move-result-object v1

    .line 64
    check-cast v1, Lf0;

    .line 65
    .line 66
    :goto_2
    invoke-virtual {v12, v0}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 67
    .line 68
    .line 69
    move-result-wide v3

    .line 70
    and-long v19, v3, v14

    .line 71
    .line 72
    invoke-virtual {v0, v3, v4, v13}, Ls;->r(JZ)Z

    .line 73
    .line 74
    .line 75
    move-result v7

    .line 76
    sget v2, Lu;->b:I

    .line 77
    .line 78
    int-to-long v3, v2

    .line 79
    move-object/from16 v21, v6

    .line 80
    .line 81
    div-long v5, v19, v3

    .line 82
    .line 83
    rem-long v3, v19, v3

    .line 84
    .line 85
    long-to-int v3, v3

    .line 86
    move-wide/from16 v22, v14

    .line 87
    .line 88
    iget-wide v14, v1, Lu7;->d:J

    .line 89
    .line 90
    cmp-long v4, v14, v5

    .line 91
    .line 92
    if-eqz v4, :cond_4

    .line 93
    .line 94
    invoke-virtual {v0, v5, v6, v1}, Ls;->f(JLf0;)Lf0;

    .line 95
    .line 96
    .line 97
    move-result-object v4

    .line 98
    if-nez v4, :cond_3

    .line 99
    .line 100
    if-eqz v7, :cond_2

    .line 101
    .line 102
    invoke-virtual {v0}, Ls;->l()Ljava/lang/Throwable;

    .line 103
    .line 104
    .line 105
    move-result-object v1

    .line 106
    new-instance v2, Ld0;

    .line 107
    .line 108
    invoke-direct {v2, v1}, Ld0;-><init>(Ljava/lang/Throwable;)V

    .line 109
    .line 110
    .line 111
    goto/16 :goto_4

    .line 112
    .line 113
    :cond_2
    move-object/from16 v6, v21

    .line 114
    .line 115
    move-wide/from16 v14, v22

    .line 116
    .line 117
    goto :goto_2

    .line 118
    :cond_3
    move-object v1, v4

    .line 119
    :cond_4
    move v14, v2

    .line 120
    move v2, v3

    .line 121
    move-wide/from16 v4, v19

    .line 122
    .line 123
    move-object/from16 v6, v21

    .line 124
    .line 125
    const/4 v13, 0x2

    .line 126
    const/4 v15, 0x1

    .line 127
    move-object/from16 v3, p1

    .line 128
    .line 129
    invoke-virtual/range {v0 .. v7}, Ls;->C(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I

    .line 130
    .line 131
    .line 132
    move-result v9

    .line 133
    if-eqz v9, :cond_e

    .line 134
    .line 135
    if-eq v9, v15, :cond_d

    .line 136
    .line 137
    if-eq v9, v13, :cond_9

    .line 138
    .line 139
    if-eq v9, v11, :cond_8

    .line 140
    .line 141
    if-eq v9, v10, :cond_6

    .line 142
    .line 143
    const/4 v2, 0x5

    .line 144
    if-ne v9, v2, :cond_5

    .line 145
    .line 146
    invoke-virtual {v1}, Lc1;->b()V

    .line 147
    .line 148
    .line 149
    :cond_5
    move-wide/from16 v14, v22

    .line 150
    .line 151
    const/4 v13, 0x0

    .line 152
    goto :goto_2

    .line 153
    :cond_6
    invoke-virtual {v0}, Ls;->k()J

    .line 154
    .line 155
    .line 156
    move-result-wide v2

    .line 157
    cmp-long v2, v4, v2

    .line 158
    .line 159
    if-gez v2, :cond_7

    .line 160
    .line 161
    invoke-virtual {v1}, Lc1;->b()V

    .line 162
    .line 163
    .line 164
    :cond_7
    invoke-virtual {v0}, Ls;->l()Ljava/lang/Throwable;

    .line 165
    .line 166
    .line 167
    move-result-object v1

    .line 168
    new-instance v2, Ld0;

    .line 169
    .line 170
    invoke-direct {v2, v1}, Ld0;-><init>(Ljava/lang/Throwable;)V

    .line 171
    .line 172
    .line 173
    goto :goto_4

    .line 174
    :cond_8
    invoke-static {v8}, Lq;->a(Ljava/lang/String;)V

    .line 175
    .line 176
    .line 177
    return-object v16

    .line 178
    :cond_9
    if-eqz v7, :cond_a

    .line 179
    .line 180
    invoke-virtual {v1}, Lu7;->i()V

    .line 181
    .line 182
    .line 183
    invoke-virtual {v0}, Ls;->l()Ljava/lang/Throwable;

    .line 184
    .line 185
    .line 186
    move-result-object v1

    .line 187
    new-instance v2, Ld0;

    .line 188
    .line 189
    invoke-direct {v2, v1}, Ld0;-><init>(Ljava/lang/Throwable;)V

    .line 190
    .line 191
    .line 192
    goto :goto_4

    .line 193
    :cond_a
    instance-of v3, v6, Ld9;

    .line 194
    .line 195
    if-eqz v3, :cond_b

    .line 196
    .line 197
    move-object/from16 v16, v6

    .line 198
    .line 199
    check-cast v16, Ld9;

    .line 200
    .line 201
    :cond_b
    move-object/from16 v3, v16

    .line 202
    .line 203
    if-eqz v3, :cond_c

    .line 204
    .line 205
    add-int/2addr v2, v14

    .line 206
    invoke-interface {v3, v1, v2}, Ld9;->a(Lf0;I)V

    .line 207
    .line 208
    .line 209
    :cond_c
    invoke-virtual {v1}, Lu7;->i()V

    .line 210
    .line 211
    .line 212
    goto/16 :goto_1

    .line 213
    .line 214
    :cond_d
    :goto_3
    move-object/from16 v2, v17

    .line 215
    .line 216
    goto :goto_4

    .line 217
    :cond_e
    invoke-virtual {v1}, Lc1;->b()V

    .line 218
    .line 219
    .line 220
    goto :goto_3

    .line 221
    :goto_4
    instance-of v1, v2, Le0;

    .line 222
    .line 223
    if-eqz v1, :cond_1c

    .line 224
    .line 225
    instance-of v1, v2, Ld0;

    .line 226
    .line 227
    if-eqz v1, :cond_1a

    .line 228
    .line 229
    goto/16 :goto_7

    .line 230
    .line 231
    :cond_f
    move-wide/from16 v22, v14

    .line 232
    .line 233
    move v15, v3

    .line 234
    sget-object v6, Lu;->d:Lp2;

    .line 235
    .line 236
    sget-object v3, Li;->a:Lsun/misc/Unsafe;

    .line 237
    .line 238
    invoke-virtual {v3, v0, v1, v2}, Lsun/misc/Unsafe;->getObjectVolatile(Ljava/lang/Object;J)Ljava/lang/Object;

    .line 239
    .line 240
    .line 241
    move-result-object v1

    .line 242
    check-cast v1, Lf0;

    .line 243
    .line 244
    :goto_5
    invoke-virtual {v12, v0}, Ljava/util/concurrent/atomic/AtomicLongFieldUpdater;->getAndIncrement(Ljava/lang/Object;)J

    .line 245
    .line 246
    .line 247
    move-result-wide v2

    .line 248
    and-long v4, v2, v22

    .line 249
    .line 250
    const/4 v9, 0x0

    .line 251
    invoke-virtual {v0, v2, v3, v9}, Ls;->r(JZ)Z

    .line 252
    .line 253
    .line 254
    move-result v7

    .line 255
    sget v14, Lu;->b:I

    .line 256
    .line 257
    int-to-long v2, v14

    .line 258
    div-long v9, v4, v2

    .line 259
    .line 260
    move-object/from16 v21, v12

    .line 261
    .line 262
    rem-long v11, v4, v2

    .line 263
    .line 264
    long-to-int v11, v11

    .line 265
    move v12, v14

    .line 266
    iget-wide v13, v1, Lu7;->d:J

    .line 267
    .line 268
    cmp-long v13, v13, v9

    .line 269
    .line 270
    if-eqz v13, :cond_11

    .line 271
    .line 272
    invoke-virtual {v0, v9, v10, v1}, Ls;->f(JLf0;)Lf0;

    .line 273
    .line 274
    .line 275
    move-result-object v9

    .line 276
    if-nez v9, :cond_10

    .line 277
    .line 278
    if-eqz v7, :cond_12

    .line 279
    .line 280
    invoke-virtual {v0}, Ls;->l()Ljava/lang/Throwable;

    .line 281
    .line 282
    .line 283
    move-result-object v1

    .line 284
    new-instance v2, Ld0;

    .line 285
    .line 286
    invoke-direct {v2, v1}, Ld0;-><init>(Ljava/lang/Throwable;)V

    .line 287
    .line 288
    .line 289
    goto/16 :goto_7

    .line 290
    .line 291
    :cond_10
    move-object v1, v9

    .line 292
    :cond_11
    move-wide v9, v2

    .line 293
    move v2, v11

    .line 294
    move-object/from16 v3, p1

    .line 295
    .line 296
    invoke-virtual/range {v0 .. v7}, Ls;->C(Lf0;ILjava/lang/Object;JLjava/lang/Object;Z)I

    .line 297
    .line 298
    .line 299
    move-result v11

    .line 300
    if-eqz v11, :cond_1b

    .line 301
    .line 302
    if-eq v11, v15, :cond_1a

    .line 303
    .line 304
    const/4 v13, 0x2

    .line 305
    if-eq v11, v13, :cond_16

    .line 306
    .line 307
    const/4 v3, 0x3

    .line 308
    if-eq v11, v3, :cond_15

    .line 309
    .line 310
    const/4 v2, 0x4

    .line 311
    if-eq v11, v2, :cond_13

    .line 312
    .line 313
    const/4 v7, 0x5

    .line 314
    if-ne v11, v7, :cond_12

    .line 315
    .line 316
    invoke-virtual {v1}, Lc1;->b()V

    .line 317
    .line 318
    .line 319
    :cond_12
    move-object/from16 v12, v21

    .line 320
    .line 321
    goto :goto_5

    .line 322
    :cond_13
    invoke-virtual {v0}, Ls;->k()J

    .line 323
    .line 324
    .line 325
    move-result-wide v2

    .line 326
    cmp-long v2, v4, v2

    .line 327
    .line 328
    if-gez v2, :cond_14

    .line 329
    .line 330
    invoke-virtual {v1}, Lc1;->b()V

    .line 331
    .line 332
    .line 333
    :cond_14
    invoke-virtual {v0}, Ls;->l()Ljava/lang/Throwable;

    .line 334
    .line 335
    .line 336
    move-result-object v1

    .line 337
    new-instance v2, Ld0;

    .line 338
    .line 339
    invoke-direct {v2, v1}, Ld0;-><init>(Ljava/lang/Throwable;)V

    .line 340
    .line 341
    .line 342
    goto :goto_7

    .line 343
    :cond_15
    invoke-static {v8}, Lq;->a(Ljava/lang/String;)V

    .line 344
    .line 345
    .line 346
    return-object v16

    .line 347
    :cond_16
    if-eqz v7, :cond_17

    .line 348
    .line 349
    invoke-virtual {v1}, Lu7;->i()V

    .line 350
    .line 351
    .line 352
    invoke-virtual {v0}, Ls;->l()Ljava/lang/Throwable;

    .line 353
    .line 354
    .line 355
    move-result-object v1

    .line 356
    new-instance v2, Ld0;

    .line 357
    .line 358
    invoke-direct {v2, v1}, Ld0;-><init>(Ljava/lang/Throwable;)V

    .line 359
    .line 360
    .line 361
    goto :goto_7

    .line 362
    :cond_17
    instance-of v3, v6, Ld9;

    .line 363
    .line 364
    if-eqz v3, :cond_18

    .line 365
    .line 366
    move-object/from16 v16, v6

    .line 367
    .line 368
    check-cast v16, Ld9;

    .line 369
    .line 370
    :cond_18
    move-object/from16 v3, v16

    .line 371
    .line 372
    if-eqz v3, :cond_19

    .line 373
    .line 374
    add-int v11, v2, v12

    .line 375
    .line 376
    invoke-interface {v3, v1, v11}, Ld9;->a(Lf0;I)V

    .line 377
    .line 378
    .line 379
    :cond_19
    iget-wide v3, v1, Lu7;->d:J

    .line 380
    .line 381
    mul-long/2addr v3, v9

    .line 382
    int-to-long v1, v2

    .line 383
    add-long/2addr v3, v1

    .line 384
    invoke-virtual {v0, v3, v4}, Ls;->c(J)V

    .line 385
    .line 386
    .line 387
    :cond_1a
    :goto_6
    move-object/from16 v2, v17

    .line 388
    .line 389
    goto :goto_7

    .line 390
    :cond_1b
    invoke-virtual {v1}, Lc1;->b()V

    .line 391
    .line 392
    .line 393
    goto :goto_6

    .line 394
    :cond_1c
    :goto_7
    instance-of v1, v2, Ld0;

    .line 395
    .line 396
    if-nez v1, :cond_1d

    .line 397
    .line 398
    return-object v17

    .line 399
    :cond_1d
    invoke-virtual {v0}, Ls;->l()Ljava/lang/Throwable;

    .line 400
    .line 401
    .line 402
    move-result-object v0

    .line 403
    throw v0
.end method

.method public final t()Z
    .registers 2

    .line 1
    iget-object p0, p0, Ld1;->q:Lp;

    .line 2
    .line 3
    sget-object v0, Lp;->c:Lp;

    .line 4
    .line 5
    if-ne p0, v0, :cond_0

    .line 6
    .line 7
    const/4 p0, 0x1

    .line 8
    return p0

    .line 9
    :cond_0
    const/4 p0, 0x0

    .line 10
    return p0
.end method
