.class public final Lu3;
.super Lw5;
.source "r8-map-id-51b7c2a698360ed2c7c4ff0c103159230dddd74318da3a5b414e75911d2d71d2"

# interfaces
.implements Lu1;


# instance fields
.field public b:Lv3;

.field public c:Lx3;

.field public d:[J

.field public e:I

.field public f:I

.field public g:I

.field public h:I

.field public i:J

.field public j:Z

.field public synthetic k:Ljava/lang/Object;

.field public final synthetic l:Lx3;

.field public final synthetic m:Lv3;


# direct methods
.method public constructor <init>(Lx3;Lv3;Lc1;)V
    .registers 4

    .line 1
    iput-object p1, p0, Lu3;->l:Lx3;

    .line 2
    .line 3
    iput-object p2, p0, Lu3;->m:Lv3;

    .line 4
    .line 5
    invoke-direct {p0, p3}, Lw5;-><init>(Lc1;)V

    .line 6
    .line 7
    .line 8
    return-void
.end method


# virtual methods
.method public final f(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 5

    .line 1
    check-cast p1, Lc6;

    .line 2
    .line 3
    check-cast p2, Lc1;

    .line 4
    .line 5
    new-instance v0, Lu3;

    .line 6
    .line 7
    iget-object v1, p0, Lu3;->l:Lx3;

    .line 8
    .line 9
    iget-object p0, p0, Lu3;->m:Lv3;

    .line 10
    .line 11
    invoke-direct {v0, v1, p0, p2}, Lu3;-><init>(Lx3;Lv3;Lc1;)V

    .line 12
    .line 13
    .line 14
    iput-object p1, v0, Lu3;->k:Ljava/lang/Object;

    .line 15
    .line 16
    sget-object p0, Ld1;->k:Ld1;

    .line 17
    .line 18
    invoke-virtual {v0, p0}, Lu3;->h(Ljava/lang/Object;)Ljava/lang/Object;

    .line 19
    .line 20
    .line 21
    move-result-object p0

    .line 22
    return-object p0
.end method

.method public final h(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 22

    .line 1
    move-object/from16 v0, p0

    .line 2
    .line 3
    iget-boolean v1, v0, Lu3;->j:Z

    .line 4
    .line 5
    const/4 v2, 0x0

    .line 6
    const/16 v3, 0x8

    .line 7
    .line 8
    const/4 v4, 0x1

    .line 9
    if-eqz v1, :cond_1

    .line 10
    .line 11
    if-ne v1, v4, :cond_0

    .line 12
    .line 13
    iget v1, v0, Lu3;->h:I

    .line 14
    .line 15
    iget v5, v0, Lu3;->g:I

    .line 16
    .line 17
    iget-wide v6, v0, Lu3;->i:J

    .line 18
    .line 19
    iget v8, v0, Lu3;->f:I

    .line 20
    .line 21
    iget v9, v0, Lu3;->e:I

    .line 22
    .line 23
    iget-object v10, v0, Lu3;->d:[J

    .line 24
    .line 25
    iget-object v11, v0, Lu3;->c:Lx3;

    .line 26
    .line 27
    iget-object v12, v0, Lu3;->b:Lv3;

    .line 28
    .line 29
    iget-object v13, v0, Lu3;->k:Ljava/lang/Object;

    .line 30
    .line 31
    check-cast v13, Lc6;

    .line 32
    .line 33
    invoke-static/range {p1 .. p1}, Lm7;->c(Ljava/lang/Object;)V

    .line 34
    .line 35
    .line 36
    goto/16 :goto_2

    .line 37
    .line 38
    :cond_0
    new-instance v0, Ljava/lang/IllegalStateException;

    .line 39
    .line 40
    const-string v1, "call to \'resume\' before \'invoke\' with coroutine"

    .line 41
    .line 42
    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    .line 43
    .line 44
    .line 45
    throw v0

    .line 46
    :cond_1
    invoke-static/range {p1 .. p1}, Lm7;->c(Ljava/lang/Object;)V

    .line 47
    .line 48
    .line 49
    iget-object v1, v0, Lu3;->k:Ljava/lang/Object;

    .line 50
    .line 51
    check-cast v1, Lc6;

    .line 52
    .line 53
    iget-object v5, v0, Lu3;->l:Lx3;

    .line 54
    .line 55
    iget-object v6, v5, Lx3;->a:[J

    .line 56
    .line 57
    array-length v7, v6

    .line 58
    add-int/lit8 v7, v7, -0x2

    .line 59
    .line 60
    if-ltz v7, :cond_5

    .line 61
    .line 62
    iget-object v8, v0, Lu3;->m:Lv3;

    .line 63
    .line 64
    move v9, v2

    .line 65
    :goto_0
    aget-wide v10, v6, v9

    .line 66
    .line 67
    not-long v12, v10

    .line 68
    const/4 v14, 0x7

    .line 69
    shl-long/2addr v12, v14

    .line 70
    and-long/2addr v12, v10

    .line 71
    const-wide v14, -0x7f7f7f7f7f7f7f80L    # -2.937446524422997E-306

    .line 72
    .line 73
    .line 74
    .line 75
    .line 76
    and-long/2addr v12, v14

    .line 77
    cmp-long v12, v12, v14

    .line 78
    .line 79
    if-eqz v12, :cond_4

    .line 80
    .line 81
    sub-int v12, v9, v7

    .line 82
    .line 83
    not-int v12, v12

    .line 84
    ushr-int/lit8 v12, v12, 0x1f

    .line 85
    .line 86
    rsub-int/lit8 v12, v12, 0x8

    .line 87
    .line 88
    move-object v13, v1

    .line 89
    move v1, v2

    .line 90
    move-wide/from16 v18, v10

    .line 91
    .line 92
    move-object v11, v5

    .line 93
    move-object v10, v6

    .line 94
    move v5, v12

    .line 95
    move-object v12, v8

    .line 96
    move v8, v9

    .line 97
    move v9, v7

    .line 98
    move-wide/from16 v6, v18

    .line 99
    .line 100
    :goto_1
    if-ge v1, v5, :cond_3

    .line 101
    .line 102
    const-wide/16 v14, 0xff

    .line 103
    .line 104
    and-long/2addr v14, v6

    .line 105
    const-wide/16 v16, 0x80

    .line 106
    .line 107
    cmp-long v14, v14, v16

    .line 108
    .line 109
    if-gez v14, :cond_2

    .line 110
    .line 111
    shl-int/lit8 v2, v8, 0x3

    .line 112
    .line 113
    add-int/2addr v2, v1

    .line 114
    iput v2, v12, Lv3;->a:I

    .line 115
    .line 116
    iget-object v3, v11, Lx3;->b:[Ljava/lang/Object;

    .line 117
    .line 118
    aget-object v2, v3, v2

    .line 119
    .line 120
    iput-object v13, v0, Lu3;->k:Ljava/lang/Object;

    .line 121
    .line 122
    iput-object v12, v0, Lu3;->b:Lv3;

    .line 123
    .line 124
    iput-object v11, v0, Lu3;->c:Lx3;

    .line 125
    .line 126
    iput-object v10, v0, Lu3;->d:[J

    .line 127
    .line 128
    iput v9, v0, Lu3;->e:I

    .line 129
    .line 130
    iput v8, v0, Lu3;->f:I

    .line 131
    .line 132
    iput-wide v6, v0, Lu3;->i:J

    .line 133
    .line 134
    iput v5, v0, Lu3;->g:I

    .line 135
    .line 136
    iput v1, v0, Lu3;->h:I

    .line 137
    .line 138
    iput-boolean v4, v0, Lu3;->j:Z

    .line 139
    .line 140
    invoke-virtual {v13, v2, v0}, Lc6;->b(Ljava/lang/Object;Lw5;)V

    .line 141
    .line 142
    .line 143
    sget-object v0, Lh1;->a:Lh1;

    .line 144
    .line 145
    return-object v0

    .line 146
    :cond_2
    :goto_2
    shr-long/2addr v6, v3

    .line 147
    add-int/2addr v1, v4

    .line 148
    goto :goto_1

    .line 149
    :cond_3
    if-ne v5, v3, :cond_5

    .line 150
    .line 151
    move v7, v9

    .line 152
    move-object v6, v10

    .line 153
    move-object v5, v11

    .line 154
    move-object v1, v13

    .line 155
    move v9, v8

    .line 156
    move-object v8, v12

    .line 157
    :cond_4
    if-eq v9, v7, :cond_5

    .line 158
    .line 159
    add-int/lit8 v9, v9, 0x1

    .line 160
    .line 161
    goto :goto_0

    .line 162
    :cond_5
    sget-object v0, Ld1;->k:Ld1;

    .line 163
    .line 164
    return-object v0
.end method
