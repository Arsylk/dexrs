.class public final Lq3;
.super Ljava/lang/Object;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"


# instance fields
.field public a:[J

.field public b:[Ljava/lang/Object;

.field public c:[I

.field public d:I

.field public e:I

.field public f:I


# virtual methods
.method public final a(I)I
    .registers 11

    .line 1
    iget v0, p0, Lq3;->d:I

    .line 2
    .line 3
    and-int/2addr p1, v0

    .line 4
    const/4 v1, 0x0

    .line 5
    :goto_0
    iget-object v2, p0, Lq3;->a:[J

    .line 6
    .line 7
    shr-int/lit8 v3, p1, 0x3

    .line 8
    .line 9
    and-int/lit8 v4, p1, 0x7

    .line 10
    .line 11
    shl-int/lit8 v4, v4, 0x3

    .line 12
    .line 13
    aget-wide v5, v2, v3

    .line 14
    .line 15
    ushr-long/2addr v5, v4

    .line 16
    add-int/lit8 v3, v3, 0x1

    .line 17
    .line 18
    aget-wide v7, v2, v3

    .line 19
    .line 20
    rsub-int/lit8 v2, v4, 0x40

    .line 21
    .line 22
    shl-long/2addr v7, v2

    .line 23
    int-to-long v2, v4

    .line 24
    neg-long v2, v2

    .line 25
    const/16 v4, 0x3f

    .line 26
    .line 27
    shr-long/2addr v2, v4

    .line 28
    and-long/2addr v7, v2

    .line 29
    or-long/2addr v5, v7

    .line 30
    not-long v2, v5

    .line 31
    const/4 v4, 0x7

    .line 32
    shl-long/2addr v2, v4

    .line 33
    and-long/2addr v5, v2

    .line 34
    const-wide v2, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 35
    .line 36
    .line 37
    .line 38
    .line 39
    and-long/2addr v5, v2

    .line 40
    const-wide/16 v2, 0x0

    .line 41
    .line 42
    cmp-long v2, v5, v2

    .line 43
    .line 44
    if-eqz v2, :cond_0

    .line 45
    .line 46
    invoke-static {v5, v6}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 47
    .line 48
    .line 49
    move-result p0

    .line 50
    shr-int/lit8 p0, p0, 0x3

    .line 51
    .line 52
    add-int/2addr p1, p0

    .line 53
    and-int/2addr p1, v0

    .line 54
    return p1

    .line 55
    :cond_0
    add-int/lit8 v1, v1, 0x8

    .line 56
    .line 57
    add-int/2addr p1, v1

    .line 58
    and-int/2addr p1, v0

    .line 59
    goto :goto_0
.end method

.method public final b(I)V
    .registers 11

    .line 1
    if-lez p1, :cond_0

    .line 2
    .line 3
    invoke-static {p1}, Ly5;->e(I)I

    .line 4
    .line 5
    .line 6
    move-result p1

    .line 7
    const/4 v0, 0x7

    .line 8
    invoke-static {v0, p1}, Ljava/lang/Math;->max(II)I

    .line 9
    .line 10
    .line 11
    move-result p1

    .line 12
    goto :goto_0

    .line 13
    :cond_0
    const/4 p1, 0x0

    .line 14
    :goto_0
    iput p1, p0, Lq3;->d:I

    .line 15
    .line 16
    if-nez p1, :cond_1

    .line 17
    .line 18
    sget-object v0, Ly5;->a:[J

    .line 19
    .line 20
    goto :goto_1

    .line 21
    :cond_1
    add-int/lit8 v0, p1, 0xf

    .line 22
    .line 23
    and-int/lit8 v0, v0, -0x8

    .line 24
    .line 25
    shr-int/lit8 v0, v0, 0x3

    .line 26
    .line 27
    new-array v0, v0, [J

    .line 28
    .line 29
    invoke-static {v0}, Li;->r([J)V

    .line 30
    .line 31
    .line 32
    :goto_1
    iput-object v0, p0, Lq3;->a:[J

    .line 33
    .line 34
    shr-int/lit8 v1, p1, 0x3

    .line 35
    .line 36
    and-int/lit8 v2, p1, 0x7

    .line 37
    .line 38
    shl-int/lit8 v2, v2, 0x3

    .line 39
    .line 40
    aget-wide v3, v0, v1

    .line 41
    .line 42
    const-wide/16 v5, 0xff

    .line 43
    .line 44
    shl-long/2addr v5, v2

    .line 45
    not-long v7, v5

    .line 46
    and-long/2addr v3, v7

    .line 47
    or-long/2addr v3, v5

    .line 48
    aput-wide v3, v0, v1

    .line 49
    .line 50
    iget v0, p0, Lq3;->d:I

    .line 51
    .line 52
    invoke-static {v0}, Ly5;->c(I)I

    .line 53
    .line 54
    .line 55
    move-result v0

    .line 56
    iget v1, p0, Lq3;->e:I

    .line 57
    .line 58
    sub-int/2addr v0, v1

    .line 59
    iput v0, p0, Lq3;->f:I

    .line 60
    .line 61
    new-array v0, p1, [Ljava/lang/Object;

    .line 62
    .line 63
    iput-object v0, p0, Lq3;->b:[Ljava/lang/Object;

    .line 64
    .line 65
    new-array p1, p1, [I

    .line 66
    .line 67
    iput-object p1, p0, Lq3;->c:[I

    .line 68
    .line 69
    return-void
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 30

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    const/4 v2, 0x1

    .line 6
    if-ne v1, v0, :cond_0

    .line 7
    .line 8
    return v2

    .line 9
    :cond_0
    instance-of v3, v1, Lq3;

    .line 10
    .line 11
    const/4 v4, 0x0

    .line 12
    if-nez v3, :cond_1

    .line 13
    .line 14
    return v4

    .line 15
    :cond_1
    check-cast v1, Lq3;

    .line 16
    .line 17
    iget v3, v1, Lq3;->e:I

    .line 18
    .line 19
    iget v5, v0, Lq3;->e:I

    .line 20
    .line 21
    if-eq v3, v5, :cond_2

    .line 22
    .line 23
    return v4

    .line 24
    :cond_2
    iget-object v3, v0, Lq3;->b:[Ljava/lang/Object;

    .line 25
    .line 26
    iget-object v5, v0, Lq3;->c:[I

    .line 27
    .line 28
    iget-object v0, v0, Lq3;->a:[J

    .line 29
    .line 30
    array-length v6, v0

    .line 31
    add-int/lit8 v6, v6, -0x2

    .line 32
    .line 33
    if-ltz v6, :cond_c

    .line 34
    .line 35
    move v7, v4

    .line 36
    :goto_0
    aget-wide v8, v0, v7

    .line 37
    .line 38
    not-long v10, v8

    .line 39
    const/4 v12, 0x7

    .line 40
    shl-long/2addr v10, v12

    .line 41
    and-long/2addr v10, v8

    .line 42
    const-wide v13, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 43
    .line 44
    .line 45
    .line 46
    .line 47
    and-long/2addr v10, v13

    .line 48
    cmp-long v10, v10, v13

    .line 49
    .line 50
    if-eqz v10, :cond_b

    .line 51
    .line 52
    sub-int v10, v7, v6

    .line 53
    .line 54
    not-int v10, v10

    .line 55
    ushr-int/lit8 v10, v10, 0x1f

    .line 56
    .line 57
    const/16 v11, 0x8

    .line 58
    .line 59
    rsub-int/lit8 v10, v10, 0x8

    .line 60
    .line 61
    move v15, v4

    .line 62
    :goto_1
    if-ge v15, v10, :cond_a

    .line 63
    .line 64
    const-wide/16 v16, 0xff

    .line 65
    .line 66
    and-long v16, v8, v16

    .line 67
    .line 68
    const-wide/16 v18, 0x80

    .line 69
    .line 70
    cmp-long v16, v16, v18

    .line 71
    .line 72
    if-gez v16, :cond_8

    .line 73
    .line 74
    shl-int/lit8 v16, v7, 0x3

    .line 75
    .line 76
    add-int v16, v16, v15

    .line 77
    .line 78
    move/from16 v17, v2

    .line 79
    .line 80
    aget-object v2, v3, v16

    .line 81
    .line 82
    move/from16 v18, v4

    .line 83
    .line 84
    aget v4, v5, v16

    .line 85
    .line 86
    if-eqz v2, :cond_3

    .line 87
    .line 88
    invoke-virtual {v2}, Ljava/lang/Object;->hashCode()I

    .line 89
    .line 90
    .line 91
    move-result v16

    .line 92
    goto :goto_2

    .line 93
    :cond_3
    move/from16 v16, v18

    .line 94
    .line 95
    :goto_2
    const v19, -0x3361d2af    # -8.293031E7f

    .line 96
    .line 97
    .line 98
    mul-int v16, v16, v19

    .line 99
    .line 100
    shl-int/lit8 v19, v16, 0x10

    .line 101
    .line 102
    xor-int v16, v16, v19

    .line 103
    .line 104
    move/from16 p0, v12

    .line 105
    .line 106
    and-int/lit8 v12, v16, 0x7f

    .line 107
    .line 108
    move-wide/from16 v19, v13

    .line 109
    .line 110
    iget v13, v1, Lq3;->d:I

    .line 111
    .line 112
    ushr-int/lit8 v16, v16, 0x7

    .line 113
    .line 114
    and-int v16, v16, v13

    .line 115
    .line 116
    move/from16 p1, v11

    .line 117
    .line 118
    move/from16 v14, v18

    .line 119
    .line 120
    :goto_3
    iget-object v11, v1, Lq3;->a:[J

    .line 121
    .line 122
    shr-int/lit8 v21, v16, 0x3

    .line 123
    .line 124
    and-int/lit8 v22, v16, 0x7

    .line 125
    .line 126
    move-object/from16 v23, v0

    .line 127
    .line 128
    shl-int/lit8 v0, v22, 0x3

    .line 129
    .line 130
    aget-wide v24, v11, v21

    .line 131
    .line 132
    ushr-long v24, v24, v0

    .line 133
    .line 134
    add-int/lit8 v21, v21, 0x1

    .line 135
    .line 136
    aget-wide v21, v11, v21

    .line 137
    .line 138
    rsub-int/lit8 v11, v0, 0x40

    .line 139
    .line 140
    shl-long v21, v21, v11

    .line 141
    .line 142
    move-wide/from16 v26, v8

    .line 143
    .line 144
    int-to-long v8, v0

    .line 145
    neg-long v8, v8

    .line 146
    const/16 v0, 0x3f

    .line 147
    .line 148
    shr-long/2addr v8, v0

    .line 149
    and-long v21, v21, v8

    .line 150
    .line 151
    or-long v8, v24, v21

    .line 152
    .line 153
    move v0, v13

    .line 154
    move v11, v14

    .line 155
    int-to-long v13, v12

    .line 156
    const-wide v21, 0x101010101010101L

    .line 157
    .line 158
    .line 159
    .line 160
    .line 161
    mul-long v13, v13, v21

    .line 162
    .line 163
    xor-long/2addr v13, v8

    .line 164
    sub-long v21, v13, v21

    .line 165
    .line 166
    not-long v13, v13

    .line 167
    and-long v21, v21, v13

    .line 168
    .line 169
    and-long v21, v21, v19

    .line 170
    .line 171
    :goto_4
    const-wide/16 v13, 0x0

    .line 172
    .line 173
    cmp-long v24, v21, v13

    .line 174
    .line 175
    if-eqz v24, :cond_4

    .line 176
    .line 177
    invoke-static/range {v21 .. v22}, Ljava/lang/Long;->numberOfTrailingZeros(J)I

    .line 178
    .line 179
    .line 180
    move-result v13

    .line 181
    shr-int/lit8 v13, v13, 0x3

    .line 182
    .line 183
    add-int v13, v16, v13

    .line 184
    .line 185
    and-int/2addr v13, v0

    .line 186
    iget-object v14, v1, Lq3;->b:[Ljava/lang/Object;

    .line 187
    .line 188
    aget-object v14, v14, v13

    .line 189
    .line 190
    invoke-static {v14, v2}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 191
    .line 192
    .line 193
    move-result v14

    .line 194
    if-nez v14, :cond_5

    .line 195
    .line 196
    const-wide/16 v13, 0x1

    .line 197
    .line 198
    sub-long v13, v21, v13

    .line 199
    .line 200
    and-long v21, v21, v13

    .line 201
    .line 202
    goto :goto_4

    .line 203
    :cond_4
    move-wide/from16 v21, v13

    .line 204
    .line 205
    not-long v13, v8

    .line 206
    const/16 v24, 0x6

    .line 207
    .line 208
    shl-long v13, v13, v24

    .line 209
    .line 210
    and-long/2addr v8, v13

    .line 211
    and-long v8, v8, v19

    .line 212
    .line 213
    cmp-long v8, v8, v21

    .line 214
    .line 215
    if-eqz v8, :cond_7

    .line 216
    .line 217
    const/4 v13, -0x1

    .line 218
    :cond_5
    if-ltz v13, :cond_6

    .line 219
    .line 220
    iget-object v0, v1, Lq3;->c:[I

    .line 221
    .line 222
    aget v0, v0, v13

    .line 223
    .line 224
    if-eq v4, v0, :cond_9

    .line 225
    .line 226
    return v18

    .line 227
    :cond_6
    new-instance v0, Ljava/util/NoSuchElementException;

    .line 228
    .line 229
    new-instance v1, Ljava/lang/StringBuilder;

    .line 230
    .line 231
    const-string v3, "There is no key "

    .line 232
    .line 233
    invoke-direct {v1, v3}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 234
    .line 235
    .line 236
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 237
    .line 238
    .line 239
    const-string v2, " in the map"

    .line 240
    .line 241
    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 242
    .line 243
    .line 244
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 245
    .line 246
    .line 247
    move-result-object v1

    .line 248
    invoke-direct {v0, v1}, Ljava/util/NoSuchElementException;-><init>(Ljava/lang/String;)V

    .line 249
    .line 250
    .line 251
    throw v0

    .line 252
    :cond_7
    add-int/lit8 v14, v11, 0x8

    .line 253
    .line 254
    add-int v16, v16, v14

    .line 255
    .line 256
    and-int v16, v16, v0

    .line 257
    .line 258
    move v13, v0

    .line 259
    move-object/from16 v0, v23

    .line 260
    .line 261
    move-wide/from16 v8, v26

    .line 262
    .line 263
    goto/16 :goto_3

    .line 264
    .line 265
    :cond_8
    move-object/from16 v23, v0

    .line 266
    .line 267
    move/from16 v17, v2

    .line 268
    .line 269
    move/from16 v18, v4

    .line 270
    .line 271
    move-wide/from16 v26, v8

    .line 272
    .line 273
    move/from16 p1, v11

    .line 274
    .line 275
    move/from16 p0, v12

    .line 276
    .line 277
    move-wide/from16 v19, v13

    .line 278
    .line 279
    :cond_9
    shr-long v8, v26, p1

    .line 280
    .line 281
    add-int/lit8 v15, v15, 0x1

    .line 282
    .line 283
    move/from16 v12, p0

    .line 284
    .line 285
    move/from16 v11, p1

    .line 286
    .line 287
    move/from16 v2, v17

    .line 288
    .line 289
    move/from16 v4, v18

    .line 290
    .line 291
    move-wide/from16 v13, v19

    .line 292
    .line 293
    move-object/from16 v0, v23

    .line 294
    .line 295
    goto/16 :goto_1

    .line 296
    .line 297
    :cond_a
    move-object/from16 v23, v0

    .line 298
    .line 299
    move/from16 v17, v2

    .line 300
    .line 301
    move/from16 v18, v4

    .line 302
    .line 303
    move v0, v11

    .line 304
    if-ne v10, v0, :cond_d

    .line 305
    .line 306
    goto :goto_5

    .line 307
    :cond_b
    move-object/from16 v23, v0

    .line 308
    .line 309
    move/from16 v17, v2

    .line 310
    .line 311
    move/from16 v18, v4

    .line 312
    .line 313
    :goto_5
    if-eq v7, v6, :cond_d

    .line 314
    .line 315
    add-int/lit8 v7, v7, 0x1

    .line 316
    .line 317
    move/from16 v2, v17

    .line 318
    .line 319
    move/from16 v4, v18

    .line 320
    .line 321
    move-object/from16 v0, v23

    .line 322
    .line 323
    goto/16 :goto_0

    .line 324
    .line 325
    :cond_c
    move/from16 v17, v2

    .line 326
    .line 327
    :cond_d
    return v17
.end method

.method public final hashCode()I
    .registers 16

    .line 1
    iget-object v0, p0, Lq3;->b:[Ljava/lang/Object;

    .line 2
    .line 3
    iget-object v1, p0, Lq3;->c:[I

    .line 4
    .line 5
    iget-object p0, p0, Lq3;->a:[J

    .line 6
    .line 7
    array-length v2, p0

    .line 8
    add-int/lit8 v2, v2, -0x2

    .line 9
    .line 10
    const/4 v3, 0x0

    .line 11
    if-ltz v2, :cond_5

    .line 12
    .line 13
    move v4, v3

    .line 14
    move v5, v4

    .line 15
    :goto_0
    aget-wide v6, p0, v4

    .line 16
    .line 17
    not-long v8, v6

    .line 18
    const/4 v10, 0x7

    .line 19
    shl-long/2addr v8, v10

    .line 20
    and-long/2addr v8, v6

    .line 21
    const-wide v10, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 22
    .line 23
    .line 24
    .line 25
    .line 26
    and-long/2addr v8, v10

    .line 27
    cmp-long v8, v8, v10

    .line 28
    .line 29
    if-eqz v8, :cond_3

    .line 30
    .line 31
    sub-int v8, v4, v2

    .line 32
    .line 33
    not-int v8, v8

    .line 34
    ushr-int/lit8 v8, v8, 0x1f

    .line 35
    .line 36
    const/16 v9, 0x8

    .line 37
    .line 38
    rsub-int/lit8 v8, v8, 0x8

    .line 39
    .line 40
    move v10, v3

    .line 41
    :goto_1
    if-ge v10, v8, :cond_2

    .line 42
    .line 43
    const-wide/16 v11, 0xff

    .line 44
    .line 45
    and-long/2addr v11, v6

    .line 46
    const-wide/16 v13, 0x80

    .line 47
    .line 48
    cmp-long v11, v11, v13

    .line 49
    .line 50
    if-gez v11, :cond_1

    .line 51
    .line 52
    shl-int/lit8 v11, v4, 0x3

    .line 53
    .line 54
    add-int/2addr v11, v10

    .line 55
    aget-object v12, v0, v11

    .line 56
    .line 57
    aget v11, v1, v11

    .line 58
    .line 59
    if-eqz v12, :cond_0

    .line 60
    .line 61
    invoke-virtual {v12}, Ljava/lang/Object;->hashCode()I

    .line 62
    .line 63
    .line 64
    move-result v12

    .line 65
    goto :goto_2

    .line 66
    :cond_0
    move v12, v3

    .line 67
    :goto_2
    invoke-static {v11}, Ljava/lang/Integer;->hashCode(I)I

    .line 68
    .line 69
    .line 70
    move-result v11

    .line 71
    xor-int/2addr v12, v11

    .line 72
    add-int/2addr v5, v12

    .line 73
    :cond_1
    shr-long/2addr v6, v9

    .line 74
    add-int/lit8 v10, v10, 0x1

    .line 75
    .line 76
    goto :goto_1

    .line 77
    :cond_2
    if-eq v8, v9, :cond_3

    .line 78
    .line 79
    return v5

    .line 80
    :cond_3
    if-eq v4, v2, :cond_4

    .line 81
    .line 82
    add-int/lit8 v4, v4, 0x1

    .line 83
    .line 84
    goto :goto_0

    .line 85
    :cond_4
    return v5

    .line 86
    :cond_5
    return v3
.end method

.method public final toString()Ljava/lang/String;
    .registers 19

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget v1, v0, Lq3;->e:I

    .line 4
    .line 5
    if-nez v1, :cond_0

    .line 6
    .line 7
    const-string v0, "{}"

    .line 8
    .line 9
    return-object v0

    .line 10
    :cond_0
    new-instance v1, Ljava/lang/StringBuilder;

    .line 11
    .line 12
    const-string v2, "{"

    .line 13
    .line 14
    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    .line 15
    .line 16
    .line 17
    iget-object v2, v0, Lq3;->b:[Ljava/lang/Object;

    .line 18
    .line 19
    iget-object v3, v0, Lq3;->c:[I

    .line 20
    .line 21
    iget-object v4, v0, Lq3;->a:[J

    .line 22
    .line 23
    array-length v5, v4

    .line 24
    add-int/lit8 v5, v5, -0x2

    .line 25
    .line 26
    if-ltz v5, :cond_5

    .line 27
    .line 28
    const/4 v6, 0x0

    .line 29
    move v7, v6

    .line 30
    move v8, v7

    .line 31
    :goto_0
    aget-wide v9, v4, v7

    .line 32
    .line 33
    not-long v11, v9

    .line 34
    const/4 v13, 0x7

    .line 35
    shl-long/2addr v11, v13

    .line 36
    and-long/2addr v11, v9

    .line 37
    const-wide v13, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 38
    .line 39
    .line 40
    .line 41
    .line 42
    and-long/2addr v11, v13

    .line 43
    cmp-long v11, v11, v13

    .line 44
    .line 45
    if-eqz v11, :cond_4

    .line 46
    .line 47
    sub-int v11, v7, v5

    .line 48
    .line 49
    not-int v11, v11

    .line 50
    ushr-int/lit8 v11, v11, 0x1f

    .line 51
    .line 52
    const/16 v12, 0x8

    .line 53
    .line 54
    rsub-int/lit8 v11, v11, 0x8

    .line 55
    .line 56
    move v13, v6

    .line 57
    :goto_1
    if-ge v13, v11, :cond_3

    .line 58
    .line 59
    const-wide/16 v14, 0xff

    .line 60
    .line 61
    and-long/2addr v14, v9

    .line 62
    const-wide/16 v16, 0x80

    .line 63
    .line 64
    cmp-long v14, v14, v16

    .line 65
    .line 66
    if-gez v14, :cond_2

    .line 67
    .line 68
    shl-int/lit8 v14, v7, 0x3

    .line 69
    .line 70
    add-int/2addr v14, v13

    .line 71
    aget-object v15, v2, v14

    .line 72
    .line 73
    aget v14, v3, v14

    .line 74
    .line 75
    if-ne v15, v0, :cond_1

    .line 76
    .line 77
    const-string v15, "(this)"

    .line 78
    .line 79
    :cond_1
    invoke-virtual {v1, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    .line 80
    .line 81
    .line 82
    const-string v15, "="

    .line 83
    .line 84
    invoke-virtual {v1, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 85
    .line 86
    .line 87
    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 88
    .line 89
    .line 90
    add-int/lit8 v8, v8, 0x1

    .line 91
    .line 92
    iget v14, v0, Lq3;->e:I

    .line 93
    .line 94
    if-ge v8, v14, :cond_2

    .line 95
    .line 96
    const-string v14, ", "

    .line 97
    .line 98
    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 99
    .line 100
    .line 101
    :cond_2
    shr-long/2addr v9, v12

    .line 102
    add-int/lit8 v13, v13, 0x1

    .line 103
    .line 104
    goto :goto_1

    .line 105
    :cond_3
    if-ne v11, v12, :cond_5

    .line 106
    .line 107
    :cond_4
    if-eq v7, v5, :cond_5

    .line 108
    .line 109
    add-int/lit8 v7, v7, 0x1

    .line 110
    .line 111
    goto :goto_0

    .line 112
    :cond_5
    const/16 v0, 0x7d

    .line 113
    .line 114
    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    .line 115
    .line 116
    .line 117
    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 118
    .line 119
    .line 120
    move-result-object v0

    .line 121
    return-object v0
.end method
