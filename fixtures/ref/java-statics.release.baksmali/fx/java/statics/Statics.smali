.class public Lfx/java/statics/Statics;
.super Ljava/lang/Object;
.source "Statics.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/statics/Statics$Consts;
    }
.end annotation


# static fields
.field public static AFTER_NULL:I = 0x5

.field public static AFTER_NULL_STR:Ljava/lang/String; = "seven"

.field public static AFTER_NULL_WIDE:J = 0x6L

.field public static final ARRAY:[I

.field public static final B:B = -0x8t

.field public static final C:C = 'Q'

.field public static final C_MAX:C = '\uffff'

.field public static final D:D = -2.5E10

.field public static final D_INF:D = Infinity

.field public static final F:F = 1.25f

.field public static final FOLDED:Ljava/lang/String; = "constant305419896true"

.field public static final F_NAN:F = NaNf

.field public static final I:I = 0x12345678

.field public static final I_ZERO:I = 0x0

.field public static final J:J = 0x123456789abcdefL

.field public static final J_SMALL:J = -0x1L

.field public static final NOW:J

.field public static NULL_FIRST:Ljava/lang/Object; = null

.field public static final OBJ:Ljava/lang/Object;

.field public static final S:S = -0x12cs

.field public static final STATE:Ljava/lang/Thread$State;

.field public static final STR:Ljava/lang/String; = "constant"

.field public static final STRINGS:[Ljava/lang/String;

.field public static final STR_EMPTY:Ljava/lang/String; = ""

.field public static final STR_NUL:Ljava/lang/String; = "\u0000"

.field public static final TYPE:Ljava/lang/Class;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/lang/Class<",
            "*>;"
        }
    .end annotation
.end field

.field public static final Z:Z = true

.field public static final Z_FALSE:Z = false

.field public static b:B

.field public static c:C

.field public static copy:[I

.field public static counter:I

.field public static d:D

.field public static f:F

.field public static i:I

.field public static j:J

.field public static o:Ljava/lang/Object;

.field public static s:S

.field public static str:Ljava/lang/String;

.field public static z:Z


# instance fields
.field public block:I

.field public final inst:I

.field public name:Ljava/lang/String;


# direct methods
.method static constructor <clinit>()V
    .registers 3

    .line 34
    const-class v0, Ljava/lang/String;

    sput-object v0, Lfx/java/statics/Statics;->TYPE:Ljava/lang/Class;

    const/4 v0, 0x2

    const/4 v1, 0x3

    const/4 v2, 0x1

    .line 35
    filled-new-array {v2, v0, v1}, [I

    move-result-object v0

    sput-object v0, Lfx/java/statics/Statics;->ARRAY:[I

    .line 36
    const-string v1, "a"

    const-string v2, "b"

    filled-new-array {v1, v2}, [Ljava/lang/String;

    move-result-object v1

    sput-object v1, Lfx/java/statics/Statics;->STRINGS:[Ljava/lang/String;

    .line 37
    new-instance v1, Ljava/lang/Object;

    invoke-direct {v1}, Ljava/lang/Object;-><init>()V

    sput-object v1, Lfx/java/statics/Statics;->OBJ:Ljava/lang/Object;

    .line 38
    invoke-static {}, Ljava/lang/System;->nanoTime()J

    move-result-wide v1

    sput-wide v1, Lfx/java/statics/Statics;->NOW:J

    .line 39
    sget-object v1, Ljava/lang/Thread$State;->NEW:Ljava/lang/Thread$State;

    sput-object v1, Lfx/java/statics/Statics;->STATE:Ljava/lang/Thread$State;

    const v1, 0x12345679

    .line 44
    sput v1, Lfx/java/statics/Statics;->counter:I

    .line 45
    invoke-virtual {v0}, [I->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [I

    sput-object v0, Lfx/java/statics/Statics;->copy:[I

    .line 46
    sget v1, Lfx/java/statics/Statics;->counter:I

    if-lez v1, :cond_0

    .line 47
    array-length v0, v0

    add-int/2addr v1, v0

    sput v1, Lfx/java/statics/Statics;->counter:I

    :cond_0
    return-void
.end method

.method public constructor <init>()V
    .registers 3

    .line 81
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 74
    const-string v0, "default"

    iput-object v0, p0, Lfx/java/statics/Statics;->name:Ljava/lang/String;

    const/4 v1, 0x7

    .line 77
    iput v1, p0, Lfx/java/statics/Statics;->block:I

    .line 78
    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "!"

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    iput-object v0, p0, Lfx/java/statics/Statics;->name:Ljava/lang/String;

    const/4 v0, 0x1

    .line 82
    iput v0, p0, Lfx/java/statics/Statics;->inst:I

    return-void
.end method

.method public constructor <init>(I)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "v"
        }
    .end annotation

    .line 86
    const-string v0, "named"

    invoke-direct {p0, p1, v0}, Lfx/java/statics/Statics;-><init>(ILjava/lang/String;)V

    return-void
.end method

.method public constructor <init>(ILjava/lang/String;)V
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "v",
            "n"
        }
    .end annotation

    .line 89
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 74
    const-string v0, "default"

    iput-object v0, p0, Lfx/java/statics/Statics;->name:Ljava/lang/String;

    const/4 v1, 0x7

    .line 77
    iput v1, p0, Lfx/java/statics/Statics;->block:I

    .line 78
    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, "!"

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 90
    iput p1, p0, Lfx/java/statics/Statics;->inst:I

    .line 91
    iput-object p2, p0, Lfx/java/statics/Statics;->name:Ljava/lang/String;

    return-void
.end method

.method public static readAll()D
    .registers 4

    .line 98
    sget-object v0, Lfx/java/statics/Statics;->NULL_FIRST:Ljava/lang/Object;

    if-nez v0, :cond_0

    const/4 v0, 0x0

    goto :goto_0

    :cond_0
    const/4 v0, 0x1

    :goto_0
    int-to-double v0, v0

    const-wide/high16 v2, 0x7ff8000000000000L    # Double.NaN

    add-double/2addr v2, v0

    sget v0, Lfx/java/statics/Statics;->AFTER_NULL:I

    int-to-double v0, v0

    add-double/2addr v2, v0

    sget-wide v0, Lfx/java/statics/Statics;->AFTER_NULL_WIDE:J

    long-to-double v0, v0

    add-double/2addr v2, v0

    sget-object v0, Lfx/java/statics/Statics;->AFTER_NULL_STR:Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v0

    int-to-double v0, v0

    add-double/2addr v2, v0

    sget-object v0, Lfx/java/statics/Statics;->TYPE:Ljava/lang/Class;

    .line 99
    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I

    move-result v0

    int-to-double v0, v0

    add-double/2addr v2, v0

    sget-object v0, Lfx/java/statics/Statics;->ARRAY:[I

    array-length v0, v0

    int-to-double v0, v0

    add-double/2addr v2, v0

    sget-object v0, Lfx/java/statics/Statics;->STRINGS:[Ljava/lang/String;

    array-length v0, v0

    int-to-double v0, v0

    add-double/2addr v2, v0

    sget-object v0, Lfx/java/statics/Statics;->OBJ:Ljava/lang/Object;

    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I

    move-result v0

    int-to-double v0, v0

    add-double/2addr v2, v0

    sget-wide v0, Lfx/java/statics/Statics;->NOW:J

    long-to-double v0, v0

    add-double/2addr v2, v0

    sget-object v0, Lfx/java/statics/Statics;->STATE:Ljava/lang/Thread$State;

    invoke-virtual {v0}, Ljava/lang/Thread$State;->ordinal()I

    move-result v0

    int-to-double v0, v0

    add-double/2addr v2, v0

    sget-object v0, Lfx/java/statics/Statics;->copy:[I

    array-length v0, v0

    int-to-double v0, v0

    add-double/2addr v2, v0

    sget v0, Lfx/java/statics/Statics;->counter:I

    int-to-double v0, v0

    add-double/2addr v2, v0

    const-wide/high16 v0, 0x4024000000000000L    # 10.0

    add-double/2addr v2, v0

    const-wide/high16 v0, 0x3ff0000000000000L    # 1.0

    add-double/2addr v2, v0

    const-wide/high16 v0, 0x4270000000000000L    # 1.099511627776E12

    add-double/2addr v2, v0

    .line 100
    sget-object v0, Lfx/java/statics/Statics$Consts;->SHARED:Ljava/lang/Object;

    invoke-virtual {v0}, Ljava/lang/Object;->hashCode()I

    move-result v0

    int-to-double v0, v0

    add-double/2addr v2, v0

    return-wide v2
.end method

.method public static readNonFinal()D
    .registers 4

    .line 122
    sget-boolean v0, Lfx/java/statics/Statics;->z:Z

    sget-byte v1, Lfx/java/statics/Statics;->b:B

    add-int/2addr v0, v1

    sget-short v1, Lfx/java/statics/Statics;->s:S

    add-int/2addr v0, v1

    sget-char v1, Lfx/java/statics/Statics;->c:C

    add-int/2addr v0, v1

    sget v1, Lfx/java/statics/Statics;->i:I

    add-int/2addr v0, v1

    int-to-long v0, v0

    sget-wide v2, Lfx/java/statics/Statics;->j:J

    add-long/2addr v0, v2

    long-to-float v0, v0

    sget v1, Lfx/java/statics/Statics;->f:F

    add-float/2addr v0, v1

    float-to-double v0, v0

    sget-wide v2, Lfx/java/statics/Statics;->d:D

    add-double/2addr v0, v2

    sget-object v2, Lfx/java/statics/Statics;->o:Ljava/lang/Object;

    invoke-virtual {v2}, Ljava/lang/Object;->hashCode()I

    move-result v2

    int-to-double v2, v2

    add-double/2addr v0, v2

    sget-object v2, Lfx/java/statics/Statics;->str:Ljava/lang/String;

    invoke-virtual {v2}, Ljava/lang/String;->length()I

    move-result v2

    int-to-double v2, v2

    add-double/2addr v0, v2

    return-wide v0
.end method

.method public static writeAll(Lfx/java/statics/Statics;)V
    .registers 6
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "src"
        }
    .end annotation

    .line 105
    iget v0, p0, Lfx/java/statics/Statics;->inst:I

    const/4 v1, 0x1

    const/4 v2, 0x0

    if-lez v0, :cond_0

    move v3, v1

    goto :goto_0

    :cond_0
    move v3, v2

    :goto_0
    sput-boolean v3, Lfx/java/statics/Statics;->z:Z

    int-to-byte v3, v0

    .line 106
    sput-byte v3, Lfx/java/statics/Statics;->b:B

    int-to-short v3, v0

    .line 107
    sput-short v3, Lfx/java/statics/Statics;->s:S

    int-to-char v3, v0

    .line 108
    sput-char v3, Lfx/java/statics/Statics;->c:C

    .line 109
    sput v0, Lfx/java/statics/Statics;->i:I

    int-to-long v3, v0

    .line 110
    sput-wide v3, Lfx/java/statics/Statics;->j:J

    int-to-float v3, v0

    .line 111
    sput v3, Lfx/java/statics/Statics;->f:F

    int-to-double v3, v0

    .line 112
    sput-wide v3, Lfx/java/statics/Statics;->d:D

    .line 113
    sput-object p0, Lfx/java/statics/Statics;->o:Ljava/lang/Object;

    .line 114
    iget-object v0, p0, Lfx/java/statics/Statics;->name:Ljava/lang/String;

    sput-object v0, Lfx/java/statics/Statics;->str:Ljava/lang/String;

    .line 115
    sput-object p0, Lfx/java/statics/Statics;->NULL_FIRST:Ljava/lang/Object;

    .line 116
    sget p0, Lfx/java/statics/Statics;->AFTER_NULL:I

    add-int/2addr p0, v1

    sput p0, Lfx/java/statics/Statics;->AFTER_NULL:I

    .line 117
    sget-object v0, Lfx/java/statics/Statics;->copy:[I

    aget v0, v0, v2

    add-int/2addr p0, v0

    sput p0, Lfx/java/statics/Statics;->counter:I

    return-void
.end method
