.class public final Ln5;
.super Le3;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Ls1;


# instance fields
.field public final synthetic b:Lo5;

.field public final synthetic c:I

.field public final synthetic d:Lq3;


# direct methods
.method public constructor <init>(Lo5;ILq3;)V
    .registers 4

    .line 1
    iput-object p1, p0, Ln5;->b:Lo5;

    .line 2
    .line 3
    iput p2, p0, Ln5;->c:I

    .line 4
    .line 5
    iput-object p3, p0, Ln5;->d:Lq3;

    .line 6
    .line 7
    const/4 p1, 0x1

    .line 8
    invoke-direct {p0, p1}, Le3;-><init>(I)V

    .line 9
    .line 10
    .line 11
    return-void
.end method


# virtual methods
.method public final g(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 23

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    move-object/from16 v1, p1

    .line 4
    .line 5
    check-cast v1, Lb1;

    .line 6
    .line 7
    iget-object v2, v0, Ln5;->b:Lo5;

    .line 8
    .line 9
    iget v3, v2, Lo5;->e:I

    .line 10
    .line 11
    iget v4, v0, Ln5;->c:I

    .line 12
    .line 13
    if-ne v3, v4, :cond_4

    .line 14
    .line 15
    iget-object v3, v2, Lo5;->f:Lq3;

    .line 16
    .line 17
    iget-object v0, v0, Ln5;->d:Lq3;

    .line 18
    .line 19
    invoke-static {v0, v3}, Lm2;->a(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 20
    .line 21
    .line 22
    move-result v3

    .line 23
    if-eqz v3, :cond_4

    .line 24
    .line 25
    instance-of v3, v1, Lb1;

    .line 26
    .line 27
    if-eqz v3, :cond_4

    .line 28
    .line 29
    iget-object v3, v0, Lq3;->a:[J

    .line 30
    .line 31
    array-length v5, v3

    .line 32
    add-int/lit8 v5, v5, -0x2

    .line 33
    .line 34
    if-ltz v5, :cond_4

    .line 35
    .line 36
    const/4 v7, 0x0

    .line 37
    :goto_0
    aget-wide v8, v3, v7

    .line 38
    .line 39
    not-long v10, v8

    .line 40
    const/4 v12, 0x7

    .line 41
    shl-long/2addr v10, v12

    .line 42
    and-long/2addr v10, v8

    .line 43
    const-wide v13, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 44
    .line 45
    .line 46
    .line 47
    .line 48
    and-long/2addr v10, v13

    .line 49
    cmp-long v10, v10, v13

    .line 50
    .line 51
    if-eqz v10, :cond_3

    .line 52
    .line 53
    sub-int v10, v7, v5

    .line 54
    .line 55
    not-int v10, v10

    .line 56
    ushr-int/lit8 v10, v10, 0x1f

    .line 57
    .line 58
    const/16 v11, 0x8

    .line 59
    .line 60
    rsub-int/lit8 v10, v10, 0x8

    .line 61
    .line 62
    const/4 v13, 0x0

    .line 63
    :goto_1
    if-ge v13, v10, :cond_2

    .line 64
    .line 65
    const-wide/16 v14, 0xff

    .line 66
    .line 67
    and-long v16, v8, v14

    .line 68
    .line 69
    const-wide/16 v18, 0x80

    .line 70
    .line 71
    cmp-long v16, v16, v18

    .line 72
    .line 73
    if-gez v16, :cond_0

    .line 74
    .line 75
    shl-int/lit8 v16, v7, 0x3

    .line 76
    .line 77
    add-int v16, v16, v13

    .line 78
    .line 79
    iget-object v6, v0, Lq3;->b:[Ljava/lang/Object;

    .line 80
    .line 81
    aget-object v6, v6, v16

    .line 82
    .line 83
    move/from16 p1, v12

    .line 84
    .line 85
    iget-object v12, v0, Lq3;->c:[I

    .line 86
    .line 87
    aget v12, v12, v16

    .line 88
    .line 89
    if-eq v12, v4, :cond_1

    .line 90
    .line 91
    iget-object v12, v1, Lb1;->g:Lp5;

    .line 92
    .line 93
    invoke-virtual {v12, v6, v2}, Lp5;->b(Ljava/lang/Object;Ljava/lang/Object;)Z

    .line 94
    .line 95
    .line 96
    iget v6, v0, Lq3;->e:I

    .line 97
    .line 98
    add-int/lit8 v6, v6, -0x1

    .line 99
    .line 100
    iput v6, v0, Lq3;->e:I

    .line 101
    .line 102
    iget-object v6, v0, Lq3;->a:[J

    .line 103
    .line 104
    iget v12, v0, Lq3;->d:I

    .line 105
    .line 106
    shr-int/lit8 v17, v16, 0x3

    .line 107
    .line 108
    and-int/lit8 v18, v16, 0x7

    .line 109
    .line 110
    shl-int/lit8 v18, v18, 0x3

    .line 111
    .line 112
    aget-wide v19, v6, v17

    .line 113
    .line 114
    shl-long v14, v14, v18

    .line 115
    .line 116
    not-long v14, v14

    .line 117
    and-long v19, v19, v14

    .line 118
    .line 119
    const-wide/16 v14, 0xfe

    .line 120
    .line 121
    shl-long v14, v14, v18

    .line 122
    .line 123
    or-long v19, v19, v14

    .line 124
    .line 125
    aput-wide v19, v6, v17

    .line 126
    .line 127
    add-int/lit8 v14, v16, -0x7

    .line 128
    .line 129
    and-int/2addr v14, v12

    .line 130
    and-int/lit8 v12, v12, 0x7

    .line 131
    .line 132
    add-int/2addr v14, v12

    .line 133
    shr-int/lit8 v14, v14, 0x3

    .line 134
    .line 135
    aput-wide v19, v6, v14

    .line 136
    .line 137
    iget-object v6, v0, Lq3;->b:[Ljava/lang/Object;

    .line 138
    .line 139
    const/4 v12, 0x0

    .line 140
    aput-object v12, v6, v16

    .line 141
    .line 142
    goto :goto_2

    .line 143
    :cond_0
    move/from16 p1, v12

    .line 144
    .line 145
    :cond_1
    :goto_2
    shr-long/2addr v8, v11

    .line 146
    add-int/lit8 v13, v13, 0x1

    .line 147
    .line 148
    move/from16 v12, p1

    .line 149
    .line 150
    goto :goto_1

    .line 151
    :cond_2
    if-ne v10, v11, :cond_4

    .line 152
    .line 153
    :cond_3
    if-eq v7, v5, :cond_4

    .line 154
    .line 155
    add-int/lit8 v7, v7, 0x1

    .line 156
    .line 157
    goto :goto_0

    .line 158
    :cond_4
    sget-object v0, Ld1;->k:Ld1;

    .line 159
    .line 160
    return-object v0
.end method
