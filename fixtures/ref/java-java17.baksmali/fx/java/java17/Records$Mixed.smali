.class public final Lfx/java/java17/Records$Mixed;
.super Lcom/android/tools/r8/RecordTag;
.source "Records.java"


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
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 6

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

    cmpl-float v0, v0, v1

    if-nez v0, :cond_0

    iget-wide v0, p0, Lfx/java/java17/Records$Mixed;->d:D

    iget-wide v2, p1, Lfx/java/java17/Records$Mixed;->d:D

    cmpl-double v0, v0, v2

    if-nez v0, :cond_0

    iget-object v0, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    iget-object p1, p1, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    invoke-static {v0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p1

    if-eqz p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 11

    iget-boolean v0, p0, Lfx/java/java17/Records$Mixed;->z:Z

    invoke-static {v0}, Ljava/lang/Boolean;->valueOf(Z)Ljava/lang/Boolean;

    move-result-object v1

    iget-byte v0, p0, Lfx/java/java17/Records$Mixed;->b:B

    invoke-static {v0}, Ljava/lang/Byte;->valueOf(B)Ljava/lang/Byte;

    move-result-object v2

    iget-short v0, p0, Lfx/java/java17/Records$Mixed;->s:S

    invoke-static {v0}, Ljava/lang/Short;->valueOf(S)Ljava/lang/Short;

    move-result-object v3

    iget-char v0, p0, Lfx/java/java17/Records$Mixed;->c:C

    invoke-static {v0}, Ljava/lang/Character;->valueOf(C)Ljava/lang/Character;

    move-result-object v4

    iget v0, p0, Lfx/java/java17/Records$Mixed;->i:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    iget-wide v6, p0, Lfx/java/java17/Records$Mixed;->j:J

    invoke-static {v6, v7}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    move-result-object v6

    iget v0, p0, Lfx/java/java17/Records$Mixed;->f:F

    invoke-static {v0}, Ljava/lang/Float;->valueOf(F)Ljava/lang/Float;

    move-result-object v7

    iget-wide v8, p0, Lfx/java/java17/Records$Mixed;->d:D

    invoke-static {v8, v9}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object v8

    iget-object v9, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    filled-new-array/range {v1 .. v9}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(ZBSCIJFDLjava/lang/String;)V
    .registers 12
    .param p1, "z"    # Z
    .param p2, "b"    # B
    .param p3, "s"    # S
    .param p4, "c"    # C
    .param p5, "i"    # I
    .param p6, "j"    # J
    .param p8, "f"    # F
    .param p9, "d"    # D
    .param p11, "str"    # Ljava/lang/String;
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
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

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
    .registers 2

    .line 42
    iget-byte v0, p0, Lfx/java/java17/Records$Mixed;->b:B

    return v0
.end method

.method public c()C
    .registers 2

    .line 42
    iget-char v0, p0, Lfx/java/java17/Records$Mixed;->c:C

    return v0
.end method

.method public d()D
    .registers 3

    .line 42
    iget-wide v0, p0, Lfx/java/java17/Records$Mixed;->d:D

    return-wide v0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 3
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 42
    invoke-direct {p0, p1}, Lfx/java/java17/Records$Mixed;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public f()F
    .registers 2

    .line 42
    iget v0, p0, Lfx/java/java17/Records$Mixed;->f:F

    return v0
.end method

.method public final hashCode()I
    .registers 12

    .line 42
    iget-boolean v0, p0, Lfx/java/java17/Records$Mixed;->z:Z

    iget-byte v1, p0, Lfx/java/java17/Records$Mixed;->b:B

    iget-short v2, p0, Lfx/java/java17/Records$Mixed;->s:S

    iget-char v3, p0, Lfx/java/java17/Records$Mixed;->c:C

    iget v4, p0, Lfx/java/java17/Records$Mixed;->i:I

    iget-wide v5, p0, Lfx/java/java17/Records$Mixed;->j:J

    iget v7, p0, Lfx/java/java17/Records$Mixed;->f:F

    iget-wide v8, p0, Lfx/java/java17/Records$Mixed;->d:D

    iget-object v10, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    invoke-static/range {v0 .. v10}, Lfx/java/java17/Records$Mixed$0;->m(ZIIIIJFDLjava/lang/Object;)I

    move-result v0

    return v0
.end method

.method public i()I
    .registers 2

    .line 42
    iget v0, p0, Lfx/java/java17/Records$Mixed;->i:I

    return v0
.end method

.method public j()J
    .registers 3

    .line 42
    iget-wide v0, p0, Lfx/java/java17/Records$Mixed;->j:J

    return-wide v0
.end method

.method public s()S
    .registers 2

    .line 42
    iget-short v0, p0, Lfx/java/java17/Records$Mixed;->s:S

    return v0
.end method

.method public str()Ljava/lang/String;
    .registers 2

    .line 42
    iget-object v0, p0, Lfx/java/java17/Records$Mixed;->str:Ljava/lang/String;

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 42
    invoke-direct {p0}, Lfx/java/java17/Records$Mixed;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Records$Mixed;

    const-string v2, "z;b;s;c;i;j;f;d;str"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public z()Z
    .registers 2

    .line 42
    iget-boolean v0, p0, Lfx/java/java17/Records$Mixed;->z:Z

    return v0
.end method
