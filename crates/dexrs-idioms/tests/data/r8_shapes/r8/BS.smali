.class public final Lr8/BS;
.super Ljava/lang/Object;

# Stands for protobuf's ByteString (mobywatel androidx.datastore.preferences.protobuf.g):
# its static EMPTY (`b`) is a default value of JT's BYTE_STRING constant.

.field public static final b:Lr8/BS;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Lr8/BS;
    invoke-direct {v0}, Lr8/BS;-><init>()V
    sput-object v0, Lr8/BS;->b:Lr8/BS;
    return-void
.end method

.method private constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
