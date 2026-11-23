.class public final Lk0;
.super Ljava/lang/Object;
.source "r8-map-id-c36f7910e5e738832dce490d4d50e433989151838492bd7b0a401d8ae62e9110"

# interfaces
.implements Lj0;


# instance fields
.field public final a:Ljava/lang/Class;


# direct methods
.method static constructor <clinit>()V
    .registers 24

    .line 1
    const-class v22, Le5;

    .line 2
    .line 3
    const-class v23, Lf5;

    .line 4
    .line 5
    const-class v1, Ln6;

    .line 6
    .line 7
    const-class v2, Lc5;

    .line 8
    .line 9
    const-class v3, Lg5;

    .line 10
    .line 11
    const-class v4, Lq7;

    .line 12
    .line 13
    const-class v5, Lh5;

    .line 14
    .line 15
    const-class v6, Li5;

    .line 16
    .line 17
    const-class v7, Lj5;

    .line 18
    .line 19
    const-class v8, Lk5;

    .line 20
    .line 21
    const-class v9, Ll5;

    .line 22
    .line 23
    const-class v10, Lm5;

    .line 24
    .line 25
    const-class v11, Ls4;

    .line 26
    .line 27
    const-class v12, Lt4;

    .line 28
    .line 29
    const-class v13, Lu4;

    .line 30
    .line 31
    const-class v14, Lv4;

    .line 32
    .line 33
    const-class v15, Lw4;

    .line 34
    .line 35
    const-class v16, Lx4;

    .line 36
    .line 37
    const-class v17, Ly4;

    .line 38
    .line 39
    const-class v18, Lz4;

    .line 40
    .line 41
    const-class v19, La5;

    .line 42
    .line 43
    const-class v20, Lb5;

    .line 44
    .line 45
    const-class v21, Ld5;

    .line 46
    .line 47
    filled-new-array/range {v1 .. v23}, [Ljava/lang/Class;

    .line 48
    .line 49
    .line 50
    move-result-object v0

    .line 51
    invoke-static {v0}, Ljava/util/Arrays;->asList([Ljava/lang/Object;)Ljava/util/List;

    .line 52
    .line 53
    .line 54
    move-result-object v0

    .line 55
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 56
    .line 57
    .line 58
    new-instance v1, Ljava/util/ArrayList;

    .line 59
    .line 60
    invoke-static {v0}, Lr0;->s(Ljava/lang/Iterable;)I

    .line 61
    .line 62
    .line 63
    move-result v2

    .line 64
    invoke-direct {v1, v2}, Ljava/util/ArrayList;-><init>(I)V

    .line 65
    .line 66
    .line 67
    invoke-interface {v0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    .line 68
    .line 69
    .line 70
    move-result-object v0

    .line 71
    const/4 v2, 0x0

    .line 72
    move v3, v2

    .line 73
    :goto_0
    invoke-interface {v0}, Ljava/util/Iterator;->hasNext()Z

    .line 74
    .line 75
    .line 76
    move-result v4

    .line 77
    if-eqz v4, :cond_1

    .line 78
    .line 79
    invoke-interface {v0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    .line 80
    .line 81
    .line 82
    move-result-object v4

    .line 83
    add-int/lit8 v5, v3, 0x1

    .line 84
    .line 85
    if-ltz v3, :cond_0

    .line 86
    .line 87
    check-cast v4, Ljava/lang/Class;

    .line 88
    .line 89
    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    .line 90
    .line 91
    .line 92
    move-result-object v3

    .line 93
    new-instance v6, Lc7;

    .line 94
    .line 95
    invoke-direct {v6, v4, v3}, Lc7;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 96
    .line 97
    .line 98
    invoke-virtual {v1, v6}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    .line 99
    .line 100
    .line 101
    move v3, v5

    .line 102
    goto :goto_0

    .line 103
    :cond_0
    new-instance v0, Ljava/lang/ArithmeticException;

    .line 104
    .line 105
    const-string v1, "Index overflow has happened."

    .line 106
    .line 107
    invoke-direct {v0, v1}, Ljava/lang/ArithmeticException;-><init>(Ljava/lang/String;)V

    .line 108
    .line 109
    .line 110
    throw v0

    .line 111
    :cond_1
    invoke-virtual {v1}, Ljava/util/ArrayList;->size()I

    .line 112
    .line 113
    .line 114
    move-result v0

    .line 115
    if-eqz v0, :cond_6

    .line 116
    .line 117
    const/4 v3, 0x1

    .line 118
    if-eq v0, v3, :cond_5

    .line 119
    .line 120
    new-instance v0, Ljava/util/LinkedHashMap;

    .line 121
    .line 122
    invoke-virtual {v1}, Ljava/util/ArrayList;->size()I

    .line 123
    .line 124
    .line 125
    move-result v3

    .line 126
    if-ltz v3, :cond_4

    .line 127
    .line 128
    const/4 v4, 0x3

    .line 129
    if-ge v3, v4, :cond_2

    .line 130
    .line 131
    add-int/lit8 v3, v3, 0x1

    .line 132
    .line 133
    goto :goto_1

    .line 134
    :cond_2
    const/high16 v4, 0x40000000    # 2.0f

    .line 135
    .line 136
    if-ge v3, v4, :cond_3

    .line 137
    .line 138
    int-to-float v3, v3

    .line 139
    const/high16 v4, 0x3f400000    # 0.75f

    .line 140
    .line 141
    div-float/2addr v3, v4

    .line 142
    const/high16 v4, 0x3f800000    # 1.0f

    .line 143
    .line 144
    add-float/2addr v3, v4

    .line 145
    float-to-int v3, v3

    .line 146
    goto :goto_1

    .line 147
    :cond_3
    const v3, 0x7fffffff

    .line 148
    .line 149
    .line 150
    :cond_4
    :goto_1
    invoke-direct {v0, v3}, Ljava/util/LinkedHashMap;-><init>(I)V

    .line 151
    .line 152
    .line 153
    invoke-virtual {v1}, Ljava/util/ArrayList;->size()I

    .line 154
    .line 155
    .line 156
    move-result v3

    .line 157
    :goto_2
    if-ge v2, v3, :cond_6

    .line 158
    .line 159
    invoke-virtual {v1, v2}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 160
    .line 161
    .line 162
    move-result-object v4

    .line 163
    add-int/lit8 v2, v2, 0x1

    .line 164
    .line 165
    check-cast v4, Lc7;

    .line 166
    .line 167
    iget-object v5, v4, Lc7;->b:Ljava/lang/Object;

    .line 168
    .line 169
    iget-object v4, v4, Lc7;->c:Ljava/lang/Object;

    .line 170
    .line 171
    invoke-interface {v0, v5, v4}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 172
    .line 173
    .line 174
    goto :goto_2

    .line 175
    :cond_5
    invoke-virtual {v1, v2}, Ljava/util/ArrayList;->get(I)Ljava/lang/Object;

    .line 176
    .line 177
    .line 178
    move-result-object v0

    .line 179
    check-cast v0, Lc7;

    .line 180
    .line 181
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 182
    .line 183
    .line 184
    iget-object v1, v0, Lc7;->b:Ljava/lang/Object;

    .line 185
    .line 186
    iget-object v0, v0, Lc7;->c:Ljava/lang/Object;

    .line 187
    .line 188
    invoke-static {v1, v0}, Ljava/util/Collections;->singletonMap(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map;

    .line 189
    .line 190
    .line 191
    move-result-object v0

    .line 192
    invoke-virtual {v0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 193
    .line 194
    .line 195
    :cond_6
    return-void
.end method

.method public constructor <init>(Ljava/lang/Class;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lk0;->a:Ljava/lang/Class;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 3

    .line 1
    instance-of v0, p1, Lk0;

    .line 2
    .line 3
    if-eqz v0, :cond_0

    .line 4
    .line 5
    invoke-static {p0}, Lc3;->e(Lk0;)Ljava/lang/Class;

    .line 6
    .line 7
    .line 8
    move-result-object p0

    .line 9
    check-cast p1, Lk0;

    .line 10
    .line 11
    invoke-static {p1}, Lc3;->e(Lk0;)Ljava/lang/Class;

    .line 12
    .line 13
    .line 14
    move-result-object p1

    .line 15
    invoke-virtual {p0, p1}, Ljava/lang/Object;->equals(Ljava/lang/Object;)Z

    .line 16
    .line 17
    .line 18
    move-result p0

    .line 19
    if-eqz p0, :cond_0

    .line 20
    .line 21
    const/4 p0, 0x1

    .line 22
    return p0

    .line 23
    :cond_0
    const/4 p0, 0x0

    .line 24
    return p0
.end method

.method public final hashCode()I
    .registers 1

    .line 1
    invoke-static {p0}, Lc3;->e(Lk0;)Ljava/lang/Class;

    .line 2
    .line 3
    .line 4
    move-result-object p0

    .line 5
    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I

    .line 6
    .line 7
    .line 8
    move-result p0

    .line 9
    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 2

    .line 1
    new-instance v0, Ljava/lang/StringBuilder;

    .line 2
    .line 3
    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    .line 4
    .line 5
    .line 6
    iget-object p0, p0, Lk0;->a:Ljava/lang/Class;

    .line 7
    .line 8
    invoke-virtual {p0}, Ljava/lang/Class;->toString()Ljava/lang/String;

    .line 9
    .line 10
    .line 11
    move-result-object p0

    .line 12
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 13
    .line 14
    .line 15
    const-string p0, " (Kotlin reflection is not available)"

    .line 16
    .line 17
    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 18
    .line 19
    .line 20
    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    .line 21
    .line 22
    .line 23
    move-result-object p0

    .line 24
    return-object p0
.end method
