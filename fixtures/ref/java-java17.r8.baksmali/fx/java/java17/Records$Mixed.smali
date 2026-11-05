.class public final Lfx/java/java17/Records$Mixed;
.super Lcom/android/tools/r8/RecordTag;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Mixed"
.end annotation


# instance fields
.field private final b:B

.field private final c:C

.field private final d:D

.field private final f:F

.field private final i:I

.field private final j:J

.field private final s:S

.field private final str:Ljava/lang/String;

.field private final z:Z


# direct methods
.method public constructor <init>(ZBSCIJFDLjava/lang/String;)V
    .registers 12
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "z",
            "b",
            "s",
            "c",
            "i",
            "j",
            "f",
            "d",
            "str"
        }
    .end annotation

    .line 42
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-boolean p1, p0, Lfx/java/java17/Records$Mixed;->z:Z

    iput-byte p2, p0, Lfx/java/java17/Records$Mixed;->b:B

    iput-short p3, p0, Lfx/java/java17/Records$Mixed;->s:S

    iput-char p4, p0, Lfx/java/java17/Records$Mixed;->c:C

    iput p5, p0, Lfx/java/java17/Records$Mixed;->i:I

    iput-wide p6, p0, Lfx/java/java17/Records$Mixed;->j:J

    iput p8, p0, Lfx/java/java17/Records$Mixed;->f:F

    iput-wide p9, p0, Lfx/java/java17/Records$Mixed;->d:D

    iput-object p11, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    return-void
.end method


# virtual methods
.method public b()B
    .registers 1

    .line 42
    iget-byte p0, p0, Lfx/java/java17/Records$Mixed;->b:B

    return p0
.end method

.method public c()C
    .registers 1

    .line 42
    iget-char p0, p0, Lfx/java/java17/Records$Mixed;->c:C

    return p0
.end method

.method public d()D
    .registers 3

    .line 42
    iget-wide v0, p0, Lfx/java/java17/Records$Mixed;->d:D

    return-wide v0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 42
    instance-of v0, p1, Lfx/java/java17/Records$Mixed;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$Mixed;

    iget-boolean v0, p0, Lfx/java/java17/Records$Mixed;->z:Z

    iget-boolean v1, p1, Lfx/java/java17/Records$Mixed;->z:Z

    if-ne v0, v1, :cond_0

    iget-byte v0, p0, Lfx/java/java17/Records$Mixed;->b:B

    iget-byte v1, p1, Lfx/java/java17/Records$Mixed;->b:B

    if-ne v0, v1, :cond_0

    iget-short v0, p0, Lfx/java/java17/Records$Mixed;->s:S

    iget-short v1, p1, Lfx/java/java17/Records$Mixed;->s:S

    if-ne v0, v1, :cond_0

    iget-char v0, p0, Lfx/java/java17/Records$Mixed;->c:C

    iget-char v1, p1, Lfx/java/java17/Records$Mixed;->c:C

    if-ne v0, v1, :cond_0

    iget v0, p0, Lfx/java/java17/Records$Mixed;->i:I

    iget v1, p1, Lfx/java/java17/Records$Mixed;->i:I

    if-ne v0, v1, :cond_0

    iget-wide v0, p0, Lfx/java/java17/Records$Mixed;->j:J

    iget-wide v2, p1, Lfx/java/java17/Records$Mixed;->j:J

    cmp-long v0, v0, v2

    if-nez v0, :cond_0

    iget v0, p0, Lfx/java/java17/Records$Mixed;->f:F

    iget v1, p1, Lfx/java/java17/Records$Mixed;->f:F

    invoke-static {v0, v1}, Ljava/lang/Float;->compare(FF)I

    move-result v0

    if-nez v0, :cond_0

    iget-wide v0, p0, Lfx/java/java17/Records$Mixed;->d:D

    iget-wide v2, p1, Lfx/java/java17/Records$Mixed;->d:D

    invoke-static {v0, v1, v2, v3}, Ljava/lang/Double;->compare(DD)I

    move-result v0

    if-nez v0, :cond_0

    iget-object p0, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    iget-object p1, p1, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    invoke-static {p0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public f()F
    .registers 1

    .line 42
    iget p0, p0, Lfx/java/java17/Records$Mixed;->f:F

    return p0
.end method

.method public final hashCode()I
    .registers 11

    .line 42
    iget-boolean v0, p0, Lfx/java/java17/Records$Mixed;->z:Z

    iget-byte v1, p0, Lfx/java/java17/Records$Mixed;->b:B

    iget-short v2, p0, Lfx/java/java17/Records$Mixed;->s:S

    iget-char v3, p0, Lfx/java/java17/Records$Mixed;->c:C

    iget v4, p0, Lfx/java/java17/Records$Mixed;->i:I

    iget-wide v5, p0, Lfx/java/java17/Records$Mixed;->j:J

    iget v7, p0, Lfx/java/java17/Records$Mixed;->f:F

    iget-wide v8, p0, Lfx/java/java17/Records$Mixed;->d:D

    iget-object p0, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    invoke-static {v0}, Ljava/lang/Boolean;->hashCode(Z)I

    move-result v0

    mul-int/lit8 v0, v0, 0x1f

    add-int/2addr v0, v1

    mul-int/lit8 v0, v0, 0x1f

    add-int/2addr v0, v2

    mul-int/lit8 v0, v0, 0x1f

    add-int/2addr v0, v3

    mul-int/lit8 v0, v0, 0x1f

    add-int/2addr v0, v4

    mul-int/lit8 v0, v0, 0x1f

    invoke-static {v5, v6}, Ljava/lang/Long;->hashCode(J)I

    move-result v1

    add-int/2addr v1, v0

    mul-int/lit8 v1, v1, 0x1f

    invoke-static {v7}, Ljava/lang/Float;->hashCode(F)I

    move-result v0

    add-int/2addr v0, v1

    mul-int/lit8 v0, v0, 0x1f

    invoke-static {v8, v9}, Ljava/lang/Double;->hashCode(D)I

    move-result v1

    add-int/2addr v1, v0

    mul-int/lit8 v1, v1, 0x1f

    invoke-static {p0}, Ljava/util/Objects;->hashCode(Ljava/lang/Object;)I

    move-result p0

    add-int/2addr p0, v1

    return p0
.end method

.method public i()I
    .registers 1

    .line 42
    iget p0, p0, Lfx/java/java17/Records$Mixed;->i:I

    return p0
.end method

.method public j()J
    .registers 3

    .line 42
    iget-wide v0, p0, Lfx/java/java17/Records$Mixed;->j:J

    return-wide v0
.end method

.method public s()S
    .registers 1

    .line 42
    iget-short p0, p0, Lfx/java/java17/Records$Mixed;->s:S

    return p0
.end method

.method public str()Ljava/lang/String;
    .registers 1

    .line 42
    iget-object p0, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    return-object p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 11

    .line 42
    iget-boolean v0, p0, Lfx/java/java17/Records$Mixed;->z:Z

    invoke-static {v0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    move-result-object v0

    iget-byte v1, p0, Lfx/java/java17/Records$Mixed;->b:B

    invoke-static {v1}, Ljava/lang/Byte;->valueOf(B)Ljava/lang/Byte;

    move-result-object v1

    iget-short v2, p0, Lfx/java/java17/Records$Mixed;->s:S

    invoke-static {v2}, Ljava/lang/Short;->valueOf(S)Ljava/lang/Short;

    move-result-object v2

    iget-char v3, p0, Lfx/java/java17/Records$Mixed;->c:C

    invoke-static {v3}, Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;

    move-result-object v3

    iget v4, p0, Lfx/java/java17/Records$Mixed;->i:I

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    iget-wide v5, p0, Lfx/java/java17/Records$Mixed;->j:J

    invoke-static {v5, v6}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    move-result-object v5

    iget v6, p0, Lfx/java/java17/Records$Mixed;->f:F

    invoke-static {v6}, Ljava/lang/Float;->valueOf(F)Ljava/lang/Float;

    move-result-object v6

    iget-wide v7, p0, Lfx/java/java17/Records$Mixed;->d:D

    invoke-static {v7, v8}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object v7

    iget-object p0, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    const/16 v8, 0x9

    new-array v8, v8, [Ljava/lang/Object;

    const/4 v9, 0x0

    aput-object v0, v8, v9

    const/4 v0, 0x1

    aput-object v1, v8, v0

    const/4 v1, 0x2

    aput-object v2, v8, v1

    const/4 v1, 0x3

    aput-object v3, v8, v1

    const/4 v1, 0x4

    aput-object v4, v8, v1

    const/4 v1, 0x5

    aput-object v5, v8, v1

    const/4 v1, 0x6

    aput-object v6, v8, v1

    const/4 v1, 0x7

    aput-object v7, v8, v1

    const/16 v1, 0x8

    aput-object p0, v8, v1

    const-string p0, "z;b;s;c;i;j;f;d;str"

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v1

    if-nez v1, :cond_0

    new-array p0, v9, [Ljava/lang/String;

    goto :goto_0

    :cond_0
    const-string v1, ";"

    invoke-virtual {p0, v1}, Ljava/lang/String;->split(Ljava/lang/String;)[Ljava/lang/String;

    move-result-object p0

    :goto_0
    new-instance v1, Ljava/lang/StringBuilder;

    const-class v2, Lfx/java/java17/Records$Mixed;

    invoke-virtual {v2}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    move-result-object v2

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    const-string v2, "["

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :goto_1
    array-length v2, p0

    if-ge v9, v2, :cond_2

    aget-object v2, p0, v9

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v2, "="

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    aget-object v2, v8, v9

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    array-length v2, p0

    sub-int/2addr v2, v0

    if-eq v9, v2, :cond_1

    const-string v2, ", "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :cond_1
    add-int/lit8 v9, v9, 0x1

    goto :goto_1

    :cond_2
    const-string p0, "]"

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public z()Z
    .registers 1

    .line 42
    iget-boolean p0, p0, Lfx/java/java17/Records$Mixed;->z:Z

    return p0
.end method
