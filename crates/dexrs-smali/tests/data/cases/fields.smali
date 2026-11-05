.class public Lfx/Fields;
.super Ljava/lang/Object;


# static fields
.field public static final a:I = 0x7
    .annotation runtime Lfx/Ann;
        value = 0x3
    .end annotation
.end field

.field public static final b:J = -0x2L

.field public static final c:F = 0.5f

.field public static final d:D = -0.0

.field public static final e:Z = true

.field public static final f:Ljava/lang/String; = "text"

.field public static final g:C = '\u0000'

.field public static final h:I

# The value of this static final field might be set in the static constructor
.field public static final i:I = 0x9

# duplicate field ignored
# .field public static i:I = 0x1


# instance fields
# There is both a static and instance field with this signature.
# You will need to rename one of these fields, including all references.
.field private a:I


# direct methods
.method static constructor <clinit>()V
    .registers 1

    sput v0, Lfx/Fields;->h:I

    sput v0, Lfx/Fields;->i:I

    return-void
.end method
